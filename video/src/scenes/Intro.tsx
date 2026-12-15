import React from 'react';
import {useCurrentFrame} from 'remotion';
import {Scene, Svg} from '../common';
import {C, MONO, SANS, lerp, ramp, sec} from '../theme';

/** Serpentine mesh inside a square, as one path. */
const serpentine = (x: number, y: number, s: number, rows: number) => {
  const step = s / rows;
  let d = `M${x} ${y + step / 2}`;
  for (let r = 0; r < rows; r++) {
    const yy = y + step / 2 + r * step;
    d += r % 2 === 0 ? ` H${x + s}` : ` H${x}`;
    if (r < rows - 1) d += ` V${yy + step}`;
  }
  return d;
};

export const Title: React.FC<{captions: boolean}> = ({captions}) => {
  const f = useCurrentFrame();
  const draw = ramp(f, 5, 50);
  const out = ramp(f, 55, 45);
  const t = ramp(f, 70, 25);
  const cx = 960;
  const cy = 400;
  const s = 220;
  const len = 4000;
  return (
    <Scene showCaptions={captions}>
      <Svg>
        {/* die */}
        <rect x={cx - s / 2 - 20} y={cy - s / 2 - 20} width={s + 40} height={s + 40} rx={10} fill={C.panel} stroke={C.faint} strokeWidth={2} />
        <path d={serpentine(cx - s / 2, cy - s / 2, s, 11)} fill="none" stroke={C.mesh} strokeWidth={3} strokeDasharray={len} strokeDashoffset={len * (1 - draw)} opacity={0.9} />
        {/* the mesh reaching off the die */}
        {[-1, 1].map((side) =>
          [0, 1, 2].map((k) => {
            const y0 = cy - 70 + k * 70;
            const x0 = cx + side * (s / 2 + 20);
            const x1 = x0 + side * lerp(0, 520, out);
            return (
              <g key={`${side}${k}`}>
                <line x1={x0} y1={y0} x2={x1} y2={y0} stroke={C.mesh} strokeWidth={3} opacity={0.85} />
                {out > 0.98 && <circle cx={x1} cy={y0} r={6} fill={C.mesh} />}
              </g>
            );
          }),
        )}
        <text x={cx} y={cy + s / 2 + 70} textAnchor="middle" fill={C.dim} fontFamily={MONO} fontSize={22} opacity={draw}>
          Baochip-1x
        </text>
      </Svg>
      <div style={{position: 'absolute', top: 690, width: '100%', textAlign: 'center', opacity: t, transform: `translateY(${(1 - t) * 20}px)`}}>
        <div style={{fontFamily: SANS, fontSize: 96, fontWeight: 700, color: C.text, letterSpacing: -1}}>BIO Tamper Mesh</div>
        <div style={{fontFamily: SANS, fontSize: 36, color: C.dim, marginTop: 14}}>
          an active tamper mesh built from the Baochip's open I/O co-processor
        </div>
      </div>
    </Scene>
  );
};

export const Problem: React.FC<{captions: boolean}> = ({captions}) => {
  const f = useCurrentFrame();
  // left: an HSM wrapped in a mesh, attacked
  const draw = ramp(f, 10, 40);
  const probeIn = ramp(f, sec(4), 30);
  const hit = f > sec(5.2);
  const wipe = ramp(f, sec(5.4), 20);
  // right: the Baochip, mesh on the die, then off the die
  const right = ramp(f, sec(8), 20);
  const extend = ramp(f, sec(11), 45);
  const lx = 260;
  const ly = 290;
  const ls = 400;
  const meshColor = hit ? C.bad : C.mesh;
  return (
    <Scene
      label="the idea"
      showCaptions={captions}
      cues={[
        {at: 0, text: 'Secure elements and HSMs wrap their keys in an active mesh: wires that are checked all the time.'},
        {at: sec(4), text: 'Cut, short or probe a wire, and the key is wiped before it can be read.'},
        {at: sec(8), text: 'The Baochip-1x has a mesh like this on the die.'},
        {at: sec(11), text: 'This project extends it off the die, to the board and the enclosure, using the BIO.'},
      ]}
    >
      <Svg>
        <text x={lx + ls / 2} y={ly - 40} textAnchor="middle" fill={C.dim} fontFamily={MONO} fontSize={24}>
          secure element / HSM
        </text>
        <rect x={lx} y={ly} width={ls} height={ls} rx={16} fill={C.panel} stroke={C.faint} strokeWidth={2} />
        <path d={serpentine(lx + 30, ly + 30, ls - 60, 13)} fill="none" stroke={meshColor} strokeWidth={3} strokeDasharray={6000} strokeDashoffset={6000 * (1 - draw)} opacity={0.8} />
        {/* key */}
        <g transform={`translate(${lx + ls / 2} ${ly + ls / 2})`} opacity={1 - wipe}>
          <rect x={-70} y={-42} width={140} height={84} rx={12} fill={C.bg} stroke={C.text} strokeWidth={2} />
          <text x={0} y={12} textAnchor="middle" fill={C.text} fontFamily={MONO} fontSize={30}>
            KEY
          </text>
        </g>
        <text x={lx + ls / 2} y={ly + ls / 2 + 12} textAnchor="middle" fill={C.bad} fontFamily={MONO} fontSize={30} opacity={wipe}>
          00 00 00 00
        </text>
        {/* probe needle */}
        <g opacity={probeIn > 0 ? 1 : 0} transform={`translate(${lerp(lx + ls + 260, lx + ls - 40, probeIn)} ${ly + 120})`}>
          <line x1={0} y1={0} x2={220} y2={-60} stroke={C.attack} strokeWidth={8} strokeLinecap="round" />
          <circle cx={0} cy={0} r={6} fill={C.attack} />
        </g>
        {hit && (
          <text x={lx + ls / 2} y={ly + ls + 60} textAnchor="middle" fill={C.bad} fontFamily={SANS} fontSize={34} fontWeight={600} opacity={wipe}>
            tamper → key wiped
          </text>
        )}

        {/* right: Baochip */}
        <g opacity={right}>
          <rect x={1180} y={250} width={520} height={480} rx={18} fill="none" stroke={C.dim} strokeWidth={2} strokeDasharray="10 10" opacity={extend} />
          <text x={1440} y={230} textAnchor="middle" fill={C.dim} fontFamily={MONO} fontSize={22} opacity={extend}>
            board / enclosure
          </text>
          <rect x={1340} y={390} width={200} height={200} rx={10} fill={C.panel} stroke={C.faint} strokeWidth={2} />
          <path d={serpentine(1360, 410, 160, 9)} fill="none" stroke={C.mesh} strokeWidth={2.5} opacity={0.8} />
          <text x={1440} y={630} textAnchor="middle" fill={C.text} fontFamily={MONO} fontSize={22}>
            on-die mesh
          </text>
          {/* off-die loops */}
          {[0, 1, 2, 3].map((k) => {
            const p = 3200;
            const y = 300 + k * 30;
            const d = `M1340 ${450 + k * 30} H${1230 + k * 12} V${y - 30} H${1650 - k * 12} V${450 + k * 30} H1540`;
            return <path key={k} d={d} fill="none" stroke={C.mesh} strokeWidth={3} strokeDasharray={p} strokeDashoffset={p * (1 - extend)} />;
          })}
          <text x={1440} y={790} textAnchor="middle" fill={C.mesh} fontFamily={SANS} fontSize={30} fontWeight={600} opacity={extend}>
            + off-die mesh, driven by the BIO
          </text>
        </g>
      </Svg>
    </Scene>
  );
};
