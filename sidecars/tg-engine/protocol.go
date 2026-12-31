package main

import (
	"encoding/json"
	"io"
	"sync"
)

// RPCRequest represents a single NDJSON command sent from the Tauri Rust host.
type RPCRequest struct {
	ID     string          `json:"id"`
	Method string          `json:"method"`
	Params json.RawMessage `json:"params,omitempty"`
}

// RPCResponse represents a single NDJSON response returned to the Rust host.
type RPCResponse struct {
	ID    string `json:"id"`
	OK    bool   `json:"ok"`
	Data  any    `json:"data,omitempty"`
	Error string `json:"error,omitempty"`
}

// RPCEvent represents an asynchronous streaming event (download progress, QR refresh, etc.).
type RPCEvent struct {
	Event string `json:"event"`
	Data  any    `json:"data"`
}

// Emitter safely serializes NDJSON lines to stdout from concurrent goroutines.
type Emitter struct {
	mu  sync.Mutex
	out io.Writer
}

func NewEmitter(out io.Writer) *Emitter {
	return &Emitter{out: out}
}

func (e *Emitter) SendOK(id string, data any) {
	e.writeJSON(RPCResponse{
		ID:   id,
		OK:   true,
		Data: data,
	})
}

func (e *Emitter) SendError(id string, errMsg string) {
	e.writeJSON(RPCResponse{
		ID:    id,
		OK:    false,
		Error: errMsg,
	})
}

func (e *Emitter) EmitEvent(event string, data any) {
	e.writeJSON(RPCEvent{
		Event: event,
		Data:  data,
	})
}

func (e *Emitter) writeJSON(v any) {
	e.mu.Lock()
	defer e.mu.Unlock()
	b, err := json.Marshal(v)
	if err != nil {
		return
	}
	b = append(b, '\n')
	_, _ = e.out.Write(b)
}
