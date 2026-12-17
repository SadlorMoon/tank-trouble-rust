//go:build windows

// Pure-Go (zero-cgo, zero third-party deps) client for the Pure-4399 zero-cheat simulator (`tank_sim.dll`).
//
// Copy `sim_client.go` and `tank_sim.dll` into your Go bot package (e.g. `package main`).
// `NewSimClient("")` automatically searches beside the executable, current directory, and `sdk/`.
package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"syscall"
	"unsafe"
)

// SimClient wraps `tank_sim.dll` via Windows LazyDLL (no cgo required).
// All FFI calls are serialized onto a single OS-locked worker goroutine so
// thread-local simulator state and error buffers in `tank_sim.dll` are never
// accessed across OS thread hops.
type SimClient struct {
	dll               *syscall.LazyDLL
	loadedPath        string
	fnAbiVersion      *syscall.LazyProc
	fnOutPtr          *syscall.LazyProc
	fnOutLen          *syscall.LazyProc
	fnRulesJSON       *syscall.LazyProc
	fnLoadObs         *syscall.LazyProc
	fnSaveSlot        *syscall.LazyProc
	fnRestoreSlot     *syscall.LazyProc
	fnStep            *syscall.LazyProc
	fnStepN           *syscall.LazyProc
	fnStateJSON       *syscall.LazyProc
	fnTraceBulletJSON *syscall.LazyProc
	fnProbe           *syscall.LazyProc
	callCh            chan func()
	doneCh            chan struct{}
}

// NewSimClient loads `tank_sim.dll`. Pass "" to auto-locate beside the executable or under `sdk/`.
func NewSimClient(explicitPath string) (*SimClient, error) {
	var candidates []string
	if explicitPath != "" {
		candidates = append(candidates, explicitPath)
	} else {
		if exe, err := os.Executable(); err == nil {
			dir := filepath.Dir(exe)
			candidates = append(candidates,
				filepath.Join(dir, "tank_sim.dll"),
				filepath.Join(dir, "sdk", "tank_sim.dll"),
				filepath.Join(dir, "..", "sdk", "tank_sim.dll"),
				filepath.Join(dir, "..", "..", "sdk", "tank_sim.dll"),
			)
		}
		candidates = append(candidates,
			"tank_sim.dll",
			filepath.Join("sdk", "tank_sim.dll"),
			filepath.Join("..", "sdk", "tank_sim.dll"),
			filepath.Join("..", "..", "sdk", "tank_sim.dll"),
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
		return nil, errors.New("cannot find tank_sim.dll (copy tank_sim.dll beside your bot binary or into sdk/)")
	}

	dll := syscall.NewLazyDLL(chosen)
	if err := dll.Load(); err != nil {
		return nil, fmt.Errorf("failed to load %s: %w", chosen, err)
	}

	c := &SimClient{
		dll:               dll,
		loadedPath:        chosen,
		fnAbiVersion:      dll.NewProc("sim_abi_version"),
		fnOutPtr:          dll.NewProc("sim_out_ptr"),
		fnOutLen:          dll.NewProc("sim_out_len"),
		fnRulesJSON:       dll.NewProc("sim_rules_json"),
		fnLoadObs:         dll.NewProc("sim_load_obs"),
		fnSaveSlot:        dll.NewProc("sim_save_slot"),
		fnRestoreSlot:     dll.NewProc("sim_restore_slot"),
		fnStep:            dll.NewProc("sim_step"),
		fnStepN:           dll.NewProc("sim_step_n"),
		fnStateJSON:       dll.NewProc("sim_state_json"),
		fnTraceBulletJSON: dll.NewProc("sim_trace_bullet_json"),
		fnProbe:           dll.NewProc("sim_probe"),
		callCh:            make(chan func()),
		doneCh:            make(chan struct{}),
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
	n, _, _ := c.fnOutLen.Call()
	length := int(uint32(n))
	if length <= 0 {
		return []byte("{}")
	}
	ptr, _, _ := c.fnOutPtr.Call()
	if ptr == 0 {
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
		r, _, _ := c.fnAbiVersion.Call()
		res = uint32(r)
	})
	return res
}

func (c *SimClient) RulesRaw() []byte {
	var out []byte
	c.onSimThread(func() {
		c.fnRulesJSON.Call()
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
	var ok uintptr
	c.onSimThread(func() {
		var p uintptr
		if len(obsJSON) > 0 {
			p = uintptr(unsafe.Pointer(&obsJSON[0]))
		}
		ok, _, _ = c.fnLoadObs.Call(p, uintptr(len(obsJSON)))
		runtime.KeepAlive(obsJSON)
		out = c.readOutBytes()
	})
	if uint32(ok) != 1 {
		return out, fmt.Errorf("sim_load_obs failed: %s", string(out))
	}
	return out, nil
}

func (c *SimClient) SaveSlot(slot uint32) bool {
	var ok uintptr
	c.onSimThread(func() {
		ok, _, _ = c.fnSaveSlot.Call(uintptr(slot))
	})
	return uint32(ok) == 1
}

func (c *SimClient) RestoreSlot(slot uint32) bool {
	var ok uintptr
	c.onSimThread(func() {
		ok, _, _ = c.fnRestoreSlot.Call(uintptr(slot))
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
		var p uintptr
		if len(masked) > 0 {
			p = uintptr(unsafe.Pointer(&masked[0]))
		}
		c.fnStep.Call(p, uintptr(len(masked)))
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
		var p uintptr
		if len(masked) > 0 {
			p = uintptr(unsafe.Pointer(&masked[0]))
		}
		c.fnStepN.Call(p, uintptr(len(masked)), uintptr(ticks))
		runtime.KeepAlive(masked)
		out = c.readOutBytes()
	})
	return out
}

func (c *SimClient) StateRaw() []byte {
	var out []byte
	c.onSimThread(func() {
		c.fnStateJSON.Call()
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
	if err := c.fnTraceBulletJSON.Find(); err != nil {
		return nil, errors.New("tank_sim.dll is missing sim_trace_bullet_json (rebuild latest tank_sim.dll)")
	}
	raw, err := json.Marshal(traceBulletReq{
		X: x, Y: y, VX: vx, VY: vy,
		Owner: owner, MaxTicks: maxTicks, TicksLeft: ticksLeft, HitOnly: hitOnly,
	})
	if err != nil {
		return nil, err
	}
	var out []byte
	c.onSimThread(func() {
		p := uintptr(unsafe.Pointer(&raw[0]))
		c.fnTraceBulletJSON.Call(p, uintptr(len(raw)))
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
	if err := c.fnProbe.Find(); err != nil {
		return nil, errors.New("sim_probe unavailable (needs sim_abi_version >= 2)")
	}
	masked := make([]byte, len(packedPlans))
	for i, k := range packedPlans {
		masked[i] = k & 0x1F
	}
	var out []byte
	c.onSimThread(func() {
		var p uintptr
		if len(masked) > 0 {
			p = uintptr(unsafe.Pointer(&masked[0]))
		}
		c.fnProbe.Call(p, uintptr(len(masked)), uintptr(stride), uintptr(ticks), uintptr(watch))
		runtime.KeepAlive(masked)
		out = c.readOutBytes()
	})
	return out, nil
}
