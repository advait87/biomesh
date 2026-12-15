import React from 'react';
import {useCurrentFrame} from 'remotion';
import {Box, Scene, Svg} from '../common';
import {C, MONO, SANS, ramp, sec} from '../theme';

const X0 = 560; // pin column
const XR = 1560; // far end of the loops
const R = 25;
const CUT_X = 1150;
const lineY = (i: number) => 250 + i * 160;

/** Point at fraction t along line i's loop (out along drive, around, back along sense). */
const along = (i: number, t: number) => {
  const yd = lineY(i);
  const a = XR - X0;
  const b = Math.PI * R;
  const s = t * (2 * a + b);
  if (s <= a) return {x: X0 + s, y: yd};
  if (s <= a + b) {
    const th = (s - a) / R - Math.PI / 2;
    return {x: XR + R * Math.cos(th), y: yd + R + R * Math.sin(th)};
  }
  return {x: XR - (s - a - b), y: yd + 2 * R};
};
/** fraction along the loop where the cut sits (on the outbound wire) */
const CUT_T = (CUT_X - X0) / (2 * (XR - X0) + Math.PI * R);

type Round = {start: number; bits: number[]};

export const Challenge: React.FC<{captions: boolean}> = ({captions}) => {
  const f = useCurrentFrame();
  const r1: Round = {start: sec(1), bits: [1, 0, 1, 1]};
  const r2: Round = {start: sec(11), bits: [1, 1, 0, 1]};
  const cutAt = sec(8.5);
  const cut = f >= cutAt;
  const round = f >= r2.start ? r2 : r1;
  const rf = f - round.start;
  const showBits = ramp(rf, 0, 10);
  const travel = Math.min(1, Math.max(0, (rf - 25) / 75));
  const readback = rf > 105;
  const rbO = ramp(rf, 105, 10);
  return (
    <Scene
      label="1 · static challenge"
      showCaptions={captions}
      cues={[
        {at: 0, text: 'First, the static check. Bit i of a fresh random word is driven onto line i, all lines at once.'},
        {at: sec(4.5), text: 'After a short settle, the core reads every far end back. All four match.'},
        {at: sec(8.5), text: 'Now cut a wire.'},
        {at: sec(11), text: 'New challenge. The cut line floats to its pull-up and reads 1 where a 0 was driven: mismatch.'},
        {at: sec(16), text: 'Shorts to a rail and bridges between wires fail the same way. Because the bits are fresh every round, a recording replayed into a cut wire is wrong half the time.'},
      ]}
    >
      <Svg>
        <Box x={170} y={200} w={300} h={640} color={C.bio} title="BIO" sub="▸ drive · ◂ sense" />
        <text x={X0 + 300} y={170} fill={C.dim} fontFamily={MONO} fontSize={26} opacity={showBits}>
          challenge = {round.bits.map(String).join(' ')}
          <tspan fill={C.faint}>{'  '}(round {round === r1 ? 'n' : 'n+1'})</tspan>
        </text>
        {[0, 1, 2, 3].map((i) => {
          const yd = lineY(i);
          const ys = yd + 2 * R;
          const bit = round.bits[i];
          const isCut = cut && i === 2;
          // line 2 is cut: its sense end floats to the pull-up and reads 1
          const got = isCut ? 1 : bit;
          const ok = got === bit;
          const p = along(i, isCut ? Math.min(travel, CUT_T) : travel);
          const d = `M${X0} ${yd} H${XR} A${R} ${R} 0 0 1 ${XR} ${ys} H${X0}`;
          return (
            <g key={i}>
              <line x1={470} y1={yd} x2={X0} y2={yd} stroke={C.faint} strokeWidth={3} />
              <line x1={470} y1={ys} x2={X0} y2={ys} stroke={C.faint} strokeWidth={3} />
              <path d={d} fill="none" stroke={isCut ? C.faint : C.mesh} strokeWidth={3} opacity={0.9} />
              {isCut && <rect x={CUT_X - 14} y={yd - 14} width={28} height={28} fill={C.bg} />}
              {isCut && (
                <text x={CUT_X} y={yd - 26} textAnchor="middle" fill={C.attack} fontFamily={SANS} fontSize={28} fontWeight={700}>
                  ✂ cut
                </text>
              )}
              <text x={X0 + 20} y={yd - 12} fill={bit ? C.mesh : C.dim} fontFamily={MONO} fontSize={28} fontWeight={700} opacity={showBits}>
                ▸ {bit}
              </text>
              {travel > 0 && travel < 1 && <circle cx={p.x} cy={p.y} r={10} fill={bit ? C.mesh : C.bg} stroke={C.mesh} strokeWidth={3} />}
              {readback && (
                <g opacity={rbO}>
                  <text x={X0 + 20} y={ys + 34} fill={ok ? C.mesh : C.bad} fontFamily={MONO} fontSize={28} fontWeight={700}>
                    ◂ {got}
                  </text>
                  <text x={X0 + 100} y={ys + 34} fill={ok ? C.good : C.bad} fontFamily={SANS} fontSize={30} fontWeight={700}>
                    {ok ? '✓' : '✗  mismatch'}
                  </text>
                </g>
              )}
              <text x={XR + 60} y={yd + R + 8} fill={C.dim} fontFamily={MONO} fontSize={20}>
                line {i}
              </text>
            </g>
          );
        })}
        {round === r2 && readback && (
          <text x={1060} y={930} textAnchor="middle" fill={C.bad} fontFamily={SANS} fontSize={34} fontWeight={600} opacity={rbO}>
            report: mismatch mask = 0b0100 → line 2
          </text>
        )}
      </Svg>
    </Scene>
  );
};
