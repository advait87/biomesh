#include <stdint.h>

#include "bio.h" // this must always be first

// BIO active tamper mesh
// ----------------------
// Each mesh "line" is a wire loop: the BIO drives one end (drive pin) and
// listens on the other end (sense pin). Every round:
//
//   1. STATIC: the host pushes a fresh TRNG word. Bit i is driven onto line i,
//      all lines at once. After `settle` cycles we read every sense pin back.
//      A cut, a short to a rail, a bridge between lines, or a fake signal
//      source all show up as mismatches, and because the pattern is fresh
//      random each round an attacker cannot pre-record or predict it.
//
//   2. TIMING: each line is toggled on its own and we count fabric-clock
//      cycles (x31, 700 MHz = 1.43 ns/count) until its sense pin follows.
//      That RC delay is a fingerprint of the physical wire: a probe adds
//      capacitance (slower), a bypass jumper removes most of the loop
//      (faster), a cut never arrives (timeout).
//
// Single-pin lines: if a line's drive mask equals its sense mask, the line is
// one pad (a guard trace, an enclosure foil, or just a bare pin on the board).
// It has no static check; its timing is "discharge the pad, release it, count
// cycles until the internal pull-up recharges it" -- the captouch principle.
// A finger or probe on the pad adds capacitance and slows the recharge.
//
// FIFOs: each BIO FIFO bank is a single shared queue -- a word the BIO pushes
// can be popped back by the BIO itself. So requests and responses use
// different banks: challenges arrive on FIFO2, reports leave on FIFO3.
// (FIFO0 is held by dabao-console's BIO loader; FIFO1 is free for other users.)
//
// Host -> BIO, FIFO2 (once at start):
//   n_lines, drive_mask[0..n), sense_mask[0..n), settle_cycles, timeout_cycles,
//   qpin_mask (single-pin line timed by quantum edge capture, 0 = none)
// Host -> BIO, FIFO2 (every round):
//   challenge (random word)
// BIO -> host, FIFO3 (every round):
//   header  = 0xB10 << 20 | (seq & 0xFF) << 12 | mismatch_mask (12 bits)
//   n_lines timing words = line << 28 | edge << 27 | delay (27 bits, 0x7FFFFFF = timeout)

#define MAXL         8
#define COUNTER_MASK 0x3FFFFFFF
#define DELAY_MAX    0x7FFFFFF
#define DISCHARGE    256 // cycles a single-pin line is held low before timing

// Arrays live at fixed addresses below the stack (sp starts at 0x1000). Letting
// the linker place them produced `addi rX, rX, 0x1d4`, whose immediate aliases
// rs2 = x20 (wait-quantum) on the BIO: erratum "BUG2 phantom-rs2". Fixed,
// 64-byte-aligned bases keep every address immediate clear of that pattern.
#define drive  ((volatile uint32_t *)0x0C00)
#define sense  ((volatile uint32_t *)0x0C40)
#define delays ((volatile uint32_t *)0x0C80)

#define POLL1(cond) if (cond) goto arrived;
#define POLL8(cond) POLL1(cond) POLL1(cond) POLL1(cond) POLL1(cond) \
                    POLL1(cond) POLL1(cond) POLL1(cond) POLL1(cond)

static inline __attribute__((always_inline)) uint32_t elapsed(uint32_t from) {
    return (aclk_counter() - from) & COUNTER_MASK;
}

static void spin(uint32_t cycles) {
    uint32_t t0 = aclk_counter();
    while (elapsed(t0) < cycles) {}
}

void main(void) {
    uint32_t n = pop_fifo2();
    if (n > MAXL) n = MAXL;
    uint32_t diff_drive = 0, all_sense = 0, single = 0;
    for (uint32_t i = 0; i < n; i++) drive[i] = pop_fifo2();
    for (uint32_t i = 0; i < n; i++) {
        sense[i] = pop_fifo2();
        all_sense |= sense[i];
        if (sense[i] == drive[i]) single |= 1u << i;
        else diff_drive |= drive[i];
    }
    uint32_t settle = pop_fifo2();
    uint32_t timeout = pop_fifo2();
    // Pad whose rising edge clocks this core's quantum (host sets the core to
    // ExternalPin mode on it): timed by hardware edge capture, 0 = none.
    uint32_t qpin = pop_fifo2();

    set_gpio_mask(diff_drive | all_sense);
    set_input_pins(all_sense);
    set_output_pins(diff_drive);
    clear_gpio_pins_n(~diff_drive); // start with every driven line low

    uint32_t seq = 0;
    while (1) {
        uint32_t challenge = pop_fifo2(); // blocks until the host supplies fresh randomness

        // ---- 1. static challenge/response (two-pin lines only) ----
        uint32_t hi = 0;
        for (uint32_t i = 0; i < n; i++) {
            if (!((single >> i) & 1) && ((challenge >> i) & 1)) hi |= drive[i];
        }
        set_gpio_pins(hi);
        clear_gpio_pins_n(~(diff_drive & ~hi));
        spin(settle);
        uint32_t pins = read_gpio_pins();
        uint32_t mismatch = 0;
        for (uint32_t i = 0; i < n; i++) {
            if ((single >> i) & 1) continue;
            uint32_t want = (challenge >> i) & 1;
            uint32_t got = (pins & sense[i]) ? 1 : 0;
            if (want != got) mismatch |= (1u << i);
        }

        // ---- 2. per-line edge timing ----
        uint32_t edges = 0;
        for (uint32_t i = 0; i < n; i++) {
            uint32_t s = sense[i];
            uint32_t edge, t0, d;
            if ((single >> i) & 1) {
                // discharge the pad, then release it to the pull-up and time the rise
                edge = 1;
                clear_gpio_pins_n(~s);
                set_output_pins(s);
                spin(DISCHARGE);
                // static check for pads: driven low, it must read low. If not,
                // the pad is shorted high (or the drive path is broken).
                if (read_gpio_pins() & s) mismatch |= (1u << i);
                if (s == qpin) {
                    // Hardware edge capture, as dabao's captouch does: release the
                    // pad and halt until its rising edge clocks the quantum, then
                    // read the 700 MHz counter. No polling, so no sampling step.
                    // (A pad shorted low never wakes us: the host's round
                    // timeout catches that and fails secure.)
                    t0 = aclk_counter();
                    set_input_pins(s);
                    wait_quantum();
                    d = elapsed(t0);
                    goto store;
                }
                t0 = aclk_counter();
                set_input_pins(s);
                // A bare pad recharges in tens of cycles, under one poll step.
                // Take 8 back-to-back samples (one instruction each, ~3 cycles)
                // and interpolate the crossing inside the burst.
                uint32_t r0, r1, r2, r3, r4, r5, r6, r7;
                __asm__ volatile(
                    "mv %0, x21\n mv %1, x21\n mv %2, x21\n mv %3, x21\n"
                    "mv %4, x21\n mv %5, x21\n mv %6, x21\n mv %7, x21\n"
                    : "=r"(r0), "=r"(r1), "=r"(r2), "=r"(r3), "=r"(r4), "=r"(r5), "=r"(r6), "=r"(r7)
                    :
                    : "memory");
                uint32_t tb = elapsed(t0);
                // The pad only rises, so if the last sample is still low the
                // edge hasn't come yet: go straight back to polling. Searching
                // for the crossing first cost ~100 cycles of blind time here.
                if (r7 & s) {
                    uint32_t k = (r0 & s) ? 0 : (r1 & s) ? 1 : (r2 & s) ? 2 : (r3 & s) ? 3
                               : (r4 & s) ? 4 : (r5 & s) ? 5 : (r6 & s) ? 6 : 7;
                    d = (tb * (k + 1)) >> 3;
                    goto store;
                }
                // slower than the burst: fall through to polling
            } else {
                edge = ((challenge >> i) & 1) ^ 1; // toggle away from the static level
                t0 = aclk_counter();
                if (edge) set_gpio_pins(drive[i]); else clear_gpio_pins_n(~drive[i]);
            }
            // Unrolled: 8 bare pin samples (read/and/branch, ~10 fabric cycles
            // each) between timeout checks, so the timestamp resolution is one
            // sample rather than one sample + the timeout arithmetic.
            // The timeout is a countdown, not a timer read: computing
            // elapsed() between sample groups left a ~33-cycle blind window, and
            // an edge landing in it read one window late (bimodal timing that
            // crossed the detector band). A decrement + branch is ~7 cycles.
            // Each group of 8 samples takes >= 64 cycles, so the budget is a
            // conservative over-estimate of the timeout; the exact delay is still
            // measured with x31 below.
            uint32_t budget = (timeout >> 6) + 1;
            if (edge) {
                do { POLL8(read_gpio_pins() & s); } while (--budget);
            } else {
                do { POLL8(!(read_gpio_pins() & s)); } while (--budget);
            }
        arrived:
            d = elapsed(t0);
            if (d > timeout) d = DELAY_MAX;
        store:
            delays[i] = d;
            if (edge) edges |= (1u << i);
        }

        push_fifo3((0xB10u << 20) | ((seq & 0xFF) << 12) | (mismatch & 0xFFF));
        for (uint32_t i = 0; i < n; i++) {
            push_fifo3((i << 28) | (((edges >> i) & 1) << 27) | (delays[i] & DELAY_MAX));
        }
        seq++;
    }
}
