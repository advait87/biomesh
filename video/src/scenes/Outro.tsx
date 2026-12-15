import React from 'react';
import {useCurrentFrame} from 'remotion';
import {Scene} from '../common';
import {C, MONO, SANS, ramp, sec} from '../theme';

const CARDS = [
  {
    t: 'BIO erratum BUG2, from ordinary C',
    b: 'Linker-placed globals produced addi rX, rX, 0x1d4, whose immediate aliases rs2 = x20 (wait-for-quantum). Arrays now live at fixed, aligned addresses.',
  },
  {
    t: 'A FIFO bank is one shared queue',
    b: 'A core can pop the word it just pushed. Challenges go in on FIFO2, reports come out on FIFO3.',
  },
  {
    t: 'bio-sim froze stimulus during APB',
    b: 'The cycle counter, scheduled pin edges and monitors all stopped during every FIFO access. Fixed; the patch is in the repo.',
  },
  {
    t: 'Polling is too coarse for a bare pad',
    b: 'A bare pad recharges faster than a polling loop can resolve on silicon. So pads are timed by hardware edge capture: the pad’s own edge clocks the BIO.',
  },
];

export const Findings: React.FC<{captions: boolean}> = ({captions}) => {
  const f = useCurrentFrame();
  return (
    <Scene
      label="things we found on the way"
      showCaptions={captions}
      cues={[
        {at: 0, text: 'Along the way: a BIO erratum that bites ordinary C code,'},
        {at: sec(4.5), text: 'a FIFO bank that is one shared queue,'},
        {at: sec(8.5), text: 'a bio-sim bug that froze pin stimulus during register access, now fixed,'},
        {at: sec(13), text: 'and polling that is too coarse for a bare pad on silicon, which is why pads use their own edge as the BIO clock. All documented.'},
      ]}
    >
      <div style={{position: 'absolute', left: 120, right: 120, top: 150, display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 36}}>
        {CARDS.map((c, i) => {
          const o = ramp(f, [10, sec(4.5), sec(8.5), sec(13)][i], 15);
          return (
            <div
              key={c.t}
              style={{
                opacity: o,
                transform: `translateY(${(1 - o) * 24}px)`,
                background: C.panel,
                border: `2px solid ${C.faint}`,
                borderRadius: 18,
                padding: '30px 36px',
                minHeight: 230,
              }}
            >
              <div style={{fontFamily: SANS, fontSize: 36, fontWeight: 700, color: C.text}}>{c.t}</div>
              <div style={{fontFamily: SANS, fontSize: 27, lineHeight: 1.45, color: C.dim, marginTop: 16}}>{c.b}</div>
            </div>
          );
        })}
      </div>
    </Scene>
  );
};

export const Outro: React.FC<{captions: boolean}> = ({captions}) => {
  const f = useCurrentFrame();
  const o = ramp(f, 5, 20);
  const o2 = ramp(f, 30, 20);
  return (
    <Scene showCaptions={captions}>
      <div style={{position: 'absolute', top: 330, width: '100%', textAlign: 'center'}}>
        <div style={{fontFamily: SANS, fontSize: 84, fontWeight: 700, color: C.text, opacity: o}}>BIO Tamper Mesh</div>
        <div style={{fontFamily: SANS, fontSize: 38, color: C.mesh, marginTop: 24, opacity: o}}>
          open RTL · reproducible · simulation and silicon
        </div>
        <div style={{fontFamily: MONO, fontSize: 40, color: C.text, marginTop: 70, opacity: o2}}>github.com/advait87/biomesh</div>
        <div style={{fontFamily: SANS, fontSize: 28, color: C.dim, marginTop: 26, opacity: o2}}>Baochip-1x · Dabao · Xous · bio-sim</div>
      </div>
    </Scene>
  );
};
