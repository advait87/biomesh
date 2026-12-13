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
// Host -> BIO, FIFO0 (once at start):
//   n_lines, drive_mask[0..n), sense_mask[0..n), settle_cycles, timeout_cycles
// Host -> BIO, FIFO0 (every round):
//   challenge (random word)
// BIO -> host, FIFO1 (every round):
//   header  = 0xB10 << 20 | (seq & 0xFF) << 12 | mismatch_mask (12 bits)
//   n_lines timing words = line << 28 | edge << 27 | delay (27 bits, 0x7FFFFFF = timeout)

#define MAXL         8
#define COUNTER_MASK 0x3FFFFFFF
#define DELAY_MAX    0x7FFFFFF

// Arrays live at fixed addresses below the stack (sp starts at 0x1000). Letting
// the linker place them produced `addi rX, rX, 0x1d4`, whose immediate aliases
// rs2 = x20 (wait-quantum) on the BIO: erratum "BUG2 phantom-rs2". Fixed,
// 64-byte-aligned bases keep every address immediate clear of that pattern.
#define drive  ((volatile uint32_t *)0x0C00)
#define sense  ((volatile uint32_t *)0x0C40)
#define delays ((volatile uint32_t *)0x0C80)

static inline __attribute__((always_inline)) uint32_t elapsed(uint32_t from) {
    return (aclk_counter() - from) & COUNTER_MASK;
}

static void spin(uint32_t cycles) {
    uint32_t t0 = aclk_counter();
    while (elapsed(t0) < cycles) {}
}

void main(void) {
    uint32_t n = pop_fifo0();
    if (n > MAXL) n = MAXL;
    uint32_t all_drive = 0, all_sense = 0;
    for (uint32_t i = 0; i < n; i++) { drive[i] = pop_fifo0(); all_drive |= drive[i]; }
    for (uint32_t i = 0; i < n; i++) { sense[i] = pop_fifo0(); all_sense |= sense[i]; }
    uint32_t settle = pop_fifo0();
    uint32_t timeout = pop_fifo0();

    set_gpio_mask(all_drive | all_sense);
    set_input_pins(all_sense);
    set_output_pins(all_drive);
    clear_gpio_pins_n(~all_drive); // start with every line low

    uint32_t seq = 0;
    while (1) {
        uint32_t challenge = pop_fifo0(); // blocks until the host supplies fresh randomness

        // ---- 1. static challenge/response ----
        uint32_t hi = 0;
        for (uint32_t i = 0; i < n; i++) {
            if ((challenge >> i) & 1) hi |= drive[i];
        }
        set_gpio_pins(hi);
        clear_gpio_pins_n(~(all_drive & ~hi));
        spin(settle);
        uint32_t pins = read_gpio_pins();
        uint32_t mismatch = 0;
        for (uint32_t i = 0; i < n; i++) {
            uint32_t want = (challenge >> i) & 1;
            uint32_t got = (pins & sense[i]) ? 1 : 0;
            if (want != got) mismatch |= (1u << i);
        }

        // ---- 2. per-line edge timing ----
        uint32_t edges = 0;
        for (uint32_t i = 0; i < n; i++) {
            uint32_t edge = ((challenge >> i) & 1) ^ 1; // toggle away from the static level
            uint32_t s = sense[i];
            uint32_t t0 = aclk_counter();
            if (edge) set_gpio_pins(drive[i]); else clear_gpio_pins_n(~drive[i]);
            uint32_t d;
            if (edge) {
                while (!(read_gpio_pins() & s)) { if (elapsed(t0) > timeout) break; }
            } else {
                while (read_gpio_pins() & s) { if (elapsed(t0) > timeout) break; }
            }
            d = elapsed(t0);
            if (d > timeout) d = DELAY_MAX;
            delays[i] = d;
            if (edge) edges |= (1u << i);
        }

        push_fifo1((0xB10u << 20) | ((seq & 0xFF) << 12) | (mismatch & 0xFFF));
        for (uint32_t i = 0; i < n; i++) {
            push_fifo1((i << 28) | (((edges >> i) & 1) << 27) | (delays[i] & DELAY_MAX));
        }
        seq++;
    }
}
