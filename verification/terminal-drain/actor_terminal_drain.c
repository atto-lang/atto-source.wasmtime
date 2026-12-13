/* Host reducer only: callers own state, serialize transitions and authenticate receipts. */
int actor_terminal_drain_step(unsigned phase, unsigned event) {
    switch (phase) {
        case 0: if (event == 0) return 1; break;
        case 1: if (event == 1) return 2; if (event == 2) return 5; break;
        case 2: if (event == 3) return 3; break;
        case 3: if (event == 4) return 4; if (event == 5) return 5; break;
        default: break;
    }
    return -1;
}
int actor_terminal_drain_refundable(unsigned phase) { return phase == 4; }
