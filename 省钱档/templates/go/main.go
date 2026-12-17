// Minimal zero-cgo Go starter bot wired to the zero-cheat simulator (`sdk/tank_sim.dll`).
//
// Build (zero external packages, zero cgo):
//   cd templates/go
//   go build -o my_go_bot.exe .
//
// When freezing a bot directory, keep `my_go_bot.exe` and `tank_sim.dll` in the same folder.
package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"math"
	"os"
)

type TankObs struct {
	ID    int     `json:"id"`
	Team  *int    `json:"team"`
	X     float64 `json:"x"`
	Y     float64 `json:"y"`
	Angle float64 `json:"angle"`
	Alive bool    `json:"alive"`
}

type MazeObs struct {
	Scale float64 `json:"scale"`
}

type TickObs struct {
	Type     string            `json:"type"`
	Round    int64             `json:"round"`
	Tick     int64             `json:"tick"`
	MyID     int               `json:"my_id"`
	Maze     MazeObs           `json:"maze"`
	Tanks    []TankObs         `json:"tanks"`
	TeamMsgs []json.RawMessage `json:"team_msgs"`
}

type BotAction struct {
	Round    int64  `json:"round"`
	Tick     int64  `json:"tick"`
	Forward  bool   `json:"forward"`
	Backward bool   `json:"backward"`
	Left     bool   `json:"left"`
	Right    bool   `json:"right"`
	Fire     bool   `json:"fire"`
	Thought  string `json:"thought"`
	Say      string `json:"say,omitempty"`
}

type TraceHitResp struct {
	HitTank *int `json:"hit_tank"`
}

func main() {
	sim, err := NewSimClient("")
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	// Warm up once at process startup so tick 0 never pays cold-load latency.
	_ = sim.RulesRaw()

	scanner := bufio.NewScanner(os.Stdin)
	scanner.Buffer(make([]byte, 256*1024), 4*1024*1024)
	writer := bufio.NewWriter(os.Stdout)

	prevFire := false
	for scanner.Scan() {
		raw := scanner.Bytes()
		if len(raw) == 0 {
			continue
		}
		var obs TickObs
		if err := json.Unmarshal(raw, &obs); err != nil {
			continue
		}
		if obs.Type == "end" {
			break
		}
		if obs.Type != "tick" {
			continue
		}

		act := BotAction{Round: obs.Round, Tick: obs.Tick}
		var me *TankObs
		for i := range obs.Tanks {
			if obs.Tanks[i].ID == obs.MyID {
				me = &obs.Tanks[i]
				break
			}
		}
		if me == nil || !me.Alive {
			prevFire = false
			b, _ := json.Marshal(act)
			writer.Write(b)
			writer.WriteByte('\n')
			writer.Flush()
			continue
		}

		// Load observation into the zero-cheat simulator (supports trace_bullet_hit / probe_raw / step_n).
		_, _ = sim.LoadObsRaw(raw)

		// Optional team chat (teammates only; max 64 chars, >= 5 ticks cooldown).
		if me.Team != nil && obs.Tick == 0 {
			act.Say = "ready"
		}
		_ = obs.TeamMsgs

		var target *TankObs
		bestDist := 1e18
		for i := range obs.Tanks {
			t := &obs.Tanks[i]
			if !t.Alive || t.ID == obs.MyID {
				continue
			}
			if me.Team != nil && t.Team != nil && *me.Team == *t.Team {
				continue
			}
			d := math.Hypot(t.X-me.X, t.Y-me.Y)
			if d < bestDist {
				bestDist = d
				target = t
			}
		}

		if target != nil {
			// Pure-4399 angle: 0 deg = up (0, -1), clockwise positive.
			goalDeg := math.Mod(math.Atan2(target.X-me.X, -(target.Y-me.Y))*180.0/math.Pi+360.0, 360.0)
			diff := math.Mod(goalDeg-me.Angle+540.0, 360.0) - 180.0
			act.Left = diff < -6.0
			act.Right = diff > 6.0
			act.Forward = math.Abs(diff) < 40.0

			safeShot := false
			if math.Abs(diff) < 12.0 && !prevFire {
				scale := obs.Maze.Scale
				if scale <= 0 {
					scale = 64.0
				}
				rad := me.Angle * math.Pi / 180.0
				muzzle := 0.28125 * scale
				speed := 0.09 * scale
				if trRaw, err := sim.TraceBulletHitRaw(
					me.X+math.Sin(rad)*muzzle,
					me.Y-math.Cos(rad)*muzzle,
					math.Sin(rad)*speed,
					-math.Cos(rad)*speed,
					int32(obs.MyID), 60, 250,
				); err == nil {
					var tr TraceHitResp
					if json.Unmarshal(trRaw, &tr) == nil {
						safeShot = tr.HitTank == nil || *tr.HitTank != obs.MyID
					}
				}
			}
			act.Fire = safeShot
			if safeShot {
				act.Thought = "试射"
			} else {
				act.Thought = "接敌"
			}
			prevFire = safeShot
		} else {
			prevFire = false
		}

		b, _ := json.Marshal(act)
		writer.Write(b)
		writer.WriteByte('\n')
		writer.Flush()
	}
}
