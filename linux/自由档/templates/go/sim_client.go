//go:build linux && cgo

// Linux x86-64 SDK. Build with CGO_ENABLED=1 and a C compiler.
package main

/*
#cgo LDFLAGS: -ldl
#include <dlfcn.h>
#include <stdlib.h>
#include <stdint.h>
static uint32_t call_abi_version(void *fn) {
    return ((uint32_t (*)(void))fn)();
}
static uint32_t call_out_len(void *fn) {
    return ((uint32_t (*)(void))fn)();
}
static const uint8_t * call_out_ptr(void *fn) {
    return ((const uint8_t * (*)(void))fn)();
}
static uint32_t call_rules_json(void *fn) {
    return ((uint32_t (*)(void))fn)();
}
static uint32_t call_load_obs(void *fn, const uint8_t * a0, size_t a1) {
    return ((uint32_t (*)(const uint8_t *, size_t))fn)(a0, a1);
}
static uint32_t call_save_slot(void *fn, uint32_t a0) {
    return ((uint32_t (*)(uint32_t))fn)(a0);
}
static uint32_t call_restore_slot(void *fn, uint32_t a0) {
    return ((uint32_t (*)(uint32_t))fn)(a0);
}
static uint32_t call_step(void *fn, const uint8_t * a0, size_t a1) {
    return ((uint32_t (*)(const uint8_t *, size_t))fn)(a0, a1);
}
static uint32_t call_step_n(void *fn, const uint8_t * a0, size_t a1, uint32_t a2) {
    return ((uint32_t (*)(const uint8_t *, size_t, uint32_t))fn)(a0, a1, a2);
}
static uint32_t call_state_json(void *fn) {
    return ((uint32_t (*)(void))fn)();
}
static uint32_t call_trace_bullet_json(void *fn, const uint8_t * a0, size_t a1) {
    return ((uint32_t (*)(const uint8_t *, size_t))fn)(a0, a1);
}
static uint32_t call_probe(void *fn, const uint8_t * a0, size_t a1, uint32_t a2, uint32_t a3, int32_t a4) {
    return ((uint32_t (*)(const uint8_t *, size_t, uint32_t, uint32_t, int32_t))fn)(a0, a1, a2, a3, a4);
}
*/
import "C"

import (
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"runtime"

	"unsafe"
)

// SimClient wraps `libtank_sim.so` via dlopen.
// All FFI calls are serialized onto a single OS-locked worker goroutine so
// thread-local simulator state and error buffers in `libtank_sim.so` are never
// accessed across OS thread hops.
type SimClient struct {
	dll               unsafe.Pointer
	loadedPath        string
	fnAbiVersion      unsafe.Pointer
	fnOutPtr          unsafe.Pointer
	fnOutLen          unsafe.Pointer
	fnRulesJSON       unsafe.Pointer
	fnLoadObs         unsafe.Pointer
	fnSaveSlot        unsafe.Pointer
	fnRestoreSlot     unsafe.Pointer
	fnStep            unsafe.Pointer
	fnStepN           unsafe.Pointer
	fnStateJSON       unsafe.Pointer
	fnTraceBulletJSON unsafe.Pointer
	fnProbe           unsafe.Pointer
	callCh            chan func()
	doneCh            chan struct{}
}

// NewSimClient loads `libtank_sim.so`. Pass "" to auto-locate beside the executable or under `sdk/`.
func NewSimClient(explicitPath string) (*SimClient, error) {
	var candidates []string
	if explicitPath != "" {
		candidates = append(candidates, explicitPath)
	} else {
		if exe, err := os.Executable(); err == nil {
			dir := filepath.Dir(exe)
			candidates = append(candidates,
				filepath.Join(dir, "libtank_sim.so"),
				filepath.Join(dir, "sdk", "libtank_sim.so"),
				filepath.Join(dir, "..", "sdk", "libtank_sim.so"),
				filepath.Join(dir, "..", "..", "sdk", "libtank_sim.so"),
			)
		}
		candidates = append(candidates,
			"libtank_sim.so",
			filepath.Join("sdk", "libtank_sim.so"),
			filepath.Join("..", "sdk", "libtank_sim.so"),
			filepath.Join("..", "..", "sdk", "libtank_sim.so"),
		)
	}

	var chosen string
	for _, p := range candidates {
		if st, err := os.Stat(p); err == nil && !st.IsDir() {
			chosen = p
			break
		}
	}
	if chosen == "" {
		return nil, errors.New("cannot find libtank_sim.so (copy libtank_sim.so beside your bot binary or into sdk/)")
	}

	absolute, err := filepath.Abs(chosen)
	if err != nil {
		return nil, err
	}
	path := C.CString(absolute)
	defer C.free(unsafe.Pointer(path))
	dll := C.dlopen(path, C.RTLD_NOW|C.RTLD_LOCAL)
	if dll == nil {
		return nil, fmt.Errorf("cannot load %s", absolute)
	}
	resolve := func(name string) unsafe.Pointer {
		key := C.CString(name)
		defer C.free(unsafe.Pointer(key))
		fn := C.dlsym(dll, key)
		if fn == nil {
			err = fmt.Errorf("missing symbol %s in %s", name, absolute)
		}
		return fn
	}
	c := &SimClient{
		dll:               dll,
		loadedPath:        chosen,
		fnAbiVersion:      resolve("sim_abi_version"),
		fnOutPtr:          resolve("sim_out_ptr"),
		fnOutLen:          resolve("sim_out_len"),
		fnRulesJSON:       resolve("sim_rules_json"),
		fnLoadObs:         resolve("sim_load_obs"),
		fnSaveSlot:        resolve("sim_save_slot"),
		fnRestoreSlot:     resolve("sim_restore_slot"),
		fnStep:            resolve("sim_step"),
		fnStepN:           resolve("sim_step_n"),
		fnStateJSON:       resolve("sim_state_json"),
		fnTraceBulletJSON: resolve("sim_trace_bullet_json"),
		fnProbe:           resolve("sim_probe"),
		callCh:            make(chan func()),
		doneCh:            make(chan struct{}),
	}
	if err != nil {
		C.dlclose(dll)
		return nil, err
	}
	go func() {
		runtime.LockOSThread()
		defer runtime.UnlockOSThread()
		defer close(c.doneCh)
		for fn := range c.callCh {
			fn()
		}
	}()
	return c, nil
}

// Close stops the dedicated OS-locked FFI worker goroutine.
func (c *SimClient) Close() {
	if c.callCh != nil {
		close(c.callCh)
		<-c.doneCh
		c.callCh = nil
		C.dlclose(c.dll)
		c.dll = nil
	}
}

func (c *SimClient) onSimThread(fn func()) {
	done := make(chan struct{})
	c.callCh <- func() {
		defer close(done)
		fn()
	}
	<-done
}

func (c *SimClient) LoadedPath() string { return c.loadedPath }

func (c *SimClient) readOutBytes() []byte {
	n := C.call_out_len(c.fnOutLen)
	length := int(uint32(n))
	if length <= 0 {
		return []byte("{}")
	}
	ptr := C.call_out_ptr(c.fnOutPtr)
	if ptr == nil {
		return []byte("{}")
	}
	src := unsafe.Slice((*byte)(unsafe.Pointer(ptr)), length)
	out := make([]byte, length)
	copy(out, src)
	return out
}

func (c *SimClient) AbiVersion() uint32 {
	var res uint32
	c.onSimThread(func() {
		r := C.call_abi_version(c.fnAbiVersion)
		res = uint32(r)
	})
	return res
}

func (c *SimClient) RulesRaw() []byte {
	var out []byte
	c.onSimThread(func() {
		C.call_rules_json(c.fnRulesJSON)
		out = c.readOutBytes()
	})
	return out
}

func (c *SimClient) Rules() (map[string]any, error) {
	var m map[string]any
	err := json.Unmarshal(c.RulesRaw(), &m)
	return m, err
}

func (c *SimClient) LoadObsRaw(obsJSON []byte) ([]byte, error) {
	var out []byte
	var ok C.uint32_t
	c.onSimThread(func() {
		var p *C.uint8_t
		if len(obsJSON) > 0 {
			p = (*C.uint8_t)(unsafe.Pointer(&obsJSON[0]))
		}
		ok = C.call_load_obs(c.fnLoadObs, p, C.size_t(len(obsJSON)))
		runtime.KeepAlive(obsJSON)
		out = c.readOutBytes()
	})
	if uint32(ok) != 1 {
		return out, fmt.Errorf("sim_load_obs failed: %s", string(out))
	}
	return out, nil
}

func (c *SimClient) SaveSlot(slot uint32) bool {
	var ok C.uint32_t
	c.onSimThread(func() {
		ok = C.call_save_slot(c.fnSaveSlot, C.uint32_t(slot))
	})
	return uint32(ok) == 1
}

func (c *SimClient) RestoreSlot(slot uint32) bool {
	var ok C.uint32_t
	c.onSimThread(func() {
		ok = C.call_restore_slot(c.fnRestoreSlot, C.uint32_t(slot))
	})
	return uint32(ok) == 1
}

// Step advances 1 tick. IMPORTANT: keys[i] controls obs.tanks[i] (list index, NOT tank.id).
func (c *SimClient) StepRaw(keys []byte) []byte {
	masked := make([]byte, len(keys))
	for i, k := range keys {
		masked[i] = k & 0x1F
	}
	var out []byte
	c.onSimThread(func() {
		var p *C.uint8_t
		if len(masked) > 0 {
			p = (*C.uint8_t)(unsafe.Pointer(&masked[0]))
		}
		C.call_step(c.fnStep, p, C.size_t(len(masked)))
		runtime.KeepAlive(masked)
		out = c.readOutBytes()
	})
	return out
}

// StepNRaw advances `ticks` ticks holding `keys` (indexed by obs.tanks list order, NOT tank.id).
func (c *SimClient) StepNRaw(keys []byte, ticks uint32) []byte {
	masked := make([]byte, len(keys))
	for i, k := range keys {
		masked[i] = k & 0x1F
	}
	var out []byte
	c.onSimThread(func() {
		var p *C.uint8_t
		if len(masked) > 0 {
			p = (*C.uint8_t)(unsafe.Pointer(&masked[0]))
		}
		C.call_step_n(c.fnStepN, p, C.size_t(len(masked)), C.uint32_t(ticks))
		runtime.KeepAlive(masked)
		out = c.readOutBytes()
	})
	return out
}

func (c *SimClient) StateRaw() []byte {
	var out []byte
	c.onSimThread(func() {
		C.call_state_json(c.fnStateJSON)
		out = c.readOutBytes()
	})
	return out
}

type traceBulletReq struct {
	X         float64 `json:"x"`
	Y         float64 `json:"y"`
	VX        float64 `json:"vx"`
	VY        float64 `json:"vy"`
	Owner     int32   `json:"owner"`
	MaxTicks  uint32  `json:"max_ticks"`
	TicksLeft uint32  `json:"ticks_left"`
	HitOnly   bool    `json:"hit_only"`
}

func (c *SimClient) traceBulletInternal(x, y, vx, vy float64, owner int32, maxTicks, ticksLeft uint32, hitOnly bool) ([]byte, error) {

	raw, err := json.Marshal(traceBulletReq{
		X: x, Y: y, VX: vx, VY: vy,
		Owner: owner, MaxTicks: maxTicks, TicksLeft: ticksLeft, HitOnly: hitOnly,
	})
	if err != nil {
		return nil, err
	}
	var out []byte
	c.onSimThread(func() {
		p := (*C.uint8_t)(unsafe.Pointer(&raw[0]))
		C.call_trace_bullet_json(c.fnTraceBulletJSON, p, C.size_t(len(raw)))
		runtime.KeepAlive(raw)
		out = c.readOutBytes()
	})
	return out, nil
}

// TraceBulletRaw traces a normal bullet with polyline points (capped at 64 vertices).
func (c *SimClient) TraceBulletRaw(x, y, vx, vy float64, owner int32, maxTicks, ticksLeft uint32) ([]byte, error) {
	return c.traceBulletInternal(x, y, vx, vy, owner, maxTicks, ticksLeft, false)
}

// TraceBulletHitRaw is the fast scalar-only variant (omits `points`), ideal for multi-angle sweeps.
func (c *SimClient) TraceBulletHitRaw(x, y, vx, vy float64, owner int32, maxTicks, ticksLeft uint32) ([]byte, error) {
	return c.traceBulletInternal(x, y, vx, vy, owner, maxTicks, ticksLeft, true)
}

// ProbeRaw evaluates packed key plans without mutating the loaded world.
// Each row has `stride` bytes indexed by obs.tanks list order (NOT tank.id); `watch` is a tank.id.
func (c *SimClient) ProbeRaw(packedPlans []byte, stride, ticks uint32, watch int32) ([]byte, error) {

	masked := make([]byte, len(packedPlans))
	for i, k := range packedPlans {
		masked[i] = k & 0x1F
	}
	var out []byte
	c.onSimThread(func() {
		var p *C.uint8_t
		if len(masked) > 0 {
			p = (*C.uint8_t)(unsafe.Pointer(&masked[0]))
		}
		C.call_probe(c.fnProbe, p, C.size_t(len(masked)), C.uint32_t(stride), C.uint32_t(ticks), C.int32_t(watch))
		runtime.KeepAlive(masked)
		out = c.readOutBytes()
	})
	return out, nil
}
