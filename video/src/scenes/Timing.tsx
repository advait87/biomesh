import React from 'react';
import {useCurrentFrame} from 'remotion';
import {Scene, Svg} from '../common';
import {C, MONO, SANS, ramp, sec} from '../theme';

// Chart: x in x31 counts (700 MHz, 1.43 ns each), y in volts (normalised).
const PX0 = 220;
const PX1 = 1660;
const PY0 = 700; // y of 0 V
const PY1 = 260; // y of 1 V
const TMAX = 320;
const X = (t: number) => PX0 + ((PX1 - PX0) * t) / TMAX;
const Y = (v: number) => PY0 + (PY1 - PY0) * v;
const VTH = 0.5;

// Illustrative first-order RC loops: 10 kOhm drive; tau in counts = R*C*0.7e9.
const tau = (pf: number) => 10e3 * pf * 1e-12 * 0.7e9;
const cross = (pf: number) => tau(pf) * Math.LN2;
const BASE_PF = 25; // enrolled loop
const PROBE_PF = BASE_PF + 15; // 10x scope probe
const BYPASS_PF = BASE_PF * 0.25; // jumper around 75 % of the loop
const BASE = cross(BASE_PF);
const SLACK = Math.max(BASE * 0.1, 24);

const curve = (pf: number, upto: number) => {
  const pts: string[] = [];
  const steps = 160;
  for (let k = 0; k <= steps; k++) {
    const t = (upto * k) / steps;
    const v = 1 - Math.exp(-t / tau(pf));
    pts.push(`${k === 0 ? 'M' : 'L'}${X(t).toFixed(1)} ${Y(v).toFixed(1)}`);
  }
  return pts.join(' ');
};

const Trace: React.FC<{f: number; start: number; pf: number; color: string; label: string; verdict?: string; verdictColor?: string}> = ({
  f,
  start,
  pf,
  color,
  label,
  verdict,
  verdictColor,
}) => {
  if (f < start) return null;
  const sweep = Math.min(1, (f - start) / 75);
  const upto = sweep * TMAX;
  const tc = cross(pf);
  const crossed = upto >= tc;
  const counter = Math.round(Math.min(upto, tc));
  return (
    <g>
      <path d={curve(pf, upto)} fill="none" stroke={color} strokeWidth={4} />
      {!crossed && <line x1={X(upto)} y1={PY1 - 20} x2={X(upto)} y2={PY0} stroke={color} strokeWidth={1.5} strokeDasharray="4 6" />}
      {crossed && (
        <g>
          <circle cx={X(tc)} cy={Y(VTH)} r={9} fill={color} />
          <line x1={X(tc)} y1={Y(VTH)} x2={X(tc)} y2={PY0 + 10} stroke={color} strokeWidth={2} strokeDasharray="6 6" />
          <text x={X(tc)} y={PY0 + 44} textAnchor="middle" fill={color} fontFamily={MONO} fontSize={24}>
            {Math.round(tc)}
          </text>
        </g>
      )}
      <text x={1700} y={300 + (label === 'enrolled' ? 0 : label === 'probe +15 pF' ? 120 : 240)} fill={color} fontFamily={MONO} fontSize={24}>
        {label}
      </text>
      <text x={1700} y={336 + (label === 'enrolled' ? 0 : label === 'probe +15 pF' ? 120 : 240)} fill={C.text} fontFamily={MONO} fontSize={30}>
        x31 = {counter}
      </text>
      {crossed && verdict && (
        <text x={1700} y={372 + (label === 'probe +15 pF' ? 120 : 240)} fill={verdictColor} fontFamily={SANS} fontSize={28} fontWeight={700} opacity={ramp(f, start + 10, 10)}>
          {verdict}
        </text>
      )}
    </g>
  );
};

export const Timing: React.FC<{captions: boolean}> = ({captions}) => {
  const f = useCurrentFrame();
  const axes = ramp(f, 0, 20);
  const band = ramp(f, sec(6.5), 20);
  return (
    <Scene
      label="2 · edge timing"
      showCaptions={captions}
      cues={[
        {at: 0, text: 'Then timing. The core toggles each line on its own and counts 700 MHz cycles until the far end follows.'},
        {at: sec(6.5), text: 'That RC delay is a fingerprint of the physical wire. It is enrolled when the mesh arms, with a tolerance band.'},
        {at: sec(10.5), text: 'A scope probe adds about 15 pF. The edge arrives late, outside the band.'},
        {at: sec(16.5), text: 'A jumper soldered around most of the loop removes capacitance. The edge arrives early.'},
        {at: sec(22), text: 'One count is 1.43 ns on the BIO’s own cycle counter. (Curves: first-order RC model, 10 kΩ × 25 pF loop.)'},
      ]}
    >
      <Svg>
        <g opacity={axes}>
          <line x1={PX0} y1={PY0} x2={PX1} y2={PY0} stroke={C.faint} strokeWidth={2} />
          <line x1={PX0} y1={PY0} x2={PX0} y2={PY1 - 30} stroke={C.faint} strokeWidth={2} />
          <text x={PX1} y={PY0 + 80} textAnchor="end" fill={C.dim} fontFamily={MONO} fontSize={22}>
            x31 counts after the drive edge →
          </text>
          <line x1={PX0} y1={Y(VTH)} x2={PX1} y2={Y(VTH)} stroke={C.faint} strokeWidth={1.5} strokeDasharray="8 8" />
          <text x={PX0 - 16} y={Y(VTH) + 8} textAnchor="end" fill={C.dim} fontFamily={MONO} fontSize={20}>
            V<tspan fontSize={14}>th</tspan>
          </text>
          <text x={PX0 - 16} y={PY0 + 8} textAnchor="end" fill={C.dim} fontFamily={MONO} fontSize={20}>
            0
          </text>
          {/* drive step */}
          <path d={`M${PX0} ${PY0 + 2} V${PY1} H${PX0 + 18}`} fill="none" stroke={C.bio} strokeWidth={3} opacity={0.8} />
          <text x={PX0 + 10} y={PY1 - 40} fill={C.bio} fontFamily={MONO} fontSize={20}>
            drive
          </text>
        </g>
        <g opacity={band}>
          <rect x={X(BASE - SLACK)} y={PY1 - 20} width={X(BASE + SLACK) - X(BASE - SLACK)} height={PY0 - PY1 + 20} fill={C.mesh} opacity={0.12} />
          <text x={X(BASE)} y={PY1 - 34} textAnchor="middle" fill={C.mesh} fontFamily={MONO} fontSize={20}>
            ±10 % or 24 counts
          </text>
        </g>
        <Trace f={f} start={sec(1.5)} pf={BASE_PF} color={C.mesh} label="enrolled" />
        <Trace f={f} start={sec(10.5)} pf={PROBE_PF} color={C.attack} label="probe +15 pF" verdict="SLOW EDGE" verdictColor={C.bad} />
        <Trace f={f} start={sec(16.5)} pf={BYPASS_PF} color={C.bio} label="bypass jumper" verdict="FAST EDGE" verdictColor={C.bad} />
      </Svg>
    </Scene>
  );
};
