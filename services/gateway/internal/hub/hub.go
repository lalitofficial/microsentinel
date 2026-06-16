// Package hub is a fan-out broadcaster: one publisher (the alert consumer),
// many subscribers (websocket clients), plus a ring buffer of recent messages
// so a freshly-connected client immediately sees the latest alerts.
package hub

import "sync"

const ringSize = 200

type Hub struct {
	mu   sync.RWMutex
	subs map[chan []byte]struct{}
	ring [][]byte
}

func New() *Hub {
	return &Hub{subs: make(map[chan []byte]struct{})}
}

func (h *Hub) Subscribe() chan []byte {
	ch := make(chan []byte, 64)
	h.mu.Lock()
	h.subs[ch] = struct{}{}
	h.mu.Unlock()
	return ch
}

func (h *Hub) Unsubscribe(ch chan []byte) {
	h.mu.Lock()
	if _, ok := h.subs[ch]; ok {
		delete(h.subs, ch)
		close(ch)
	}
	h.mu.Unlock()
}

// Broadcast sends to every subscriber, dropping messages to slow clients
// rather than blocking the publisher.
func (h *Hub) Broadcast(msg []byte) {
	h.mu.Lock()
	h.ring = append(h.ring, msg)
	if len(h.ring) > ringSize {
		h.ring = h.ring[len(h.ring)-ringSize:]
	}
	for ch := range h.subs {
		select {
		case ch <- msg:
		default:
		}
	}
	h.mu.Unlock()
}

func (h *Hub) Recent() [][]byte {
	h.mu.RLock()
	defer h.mu.RUnlock()
	out := make([][]byte, len(h.ring))
	copy(out, h.ring)
	return out
}

func (h *Hub) SubscriberCount() int {
	h.mu.RLock()
	defer h.mu.RUnlock()
	return len(h.subs)
}
