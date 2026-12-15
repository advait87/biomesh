import React from 'react';
import {useCurrentFrame} from 'remotion';
import {Box, Scene, Svg} from '../common';
import {C, MONO, SANS, lerp, ramp, sec} from '../theme';

/** A dot travelling along a straight arrow, repeating every `period` frames. */
const Packet: React.FC<{f: number; x1: number; y1: number; x2: number; y2: number; start: number; period: number; color: string; label?: string}> = ({
  f,
  x1,
  y1,
  x2,
  y2,
  start,
  period,
  color,
  label,
}) => {
  if (f < start) return null;
  const t = ((f - start) % period) / (period * 0.6);
  if (t > 1) return null;
  const x = lerp(x1, x2, t);
  const y = lerp(y1, y2, t);
  return (
    <g>
      <circle cx={x} cy={y} r={9} fill={color} />
      {label && (
        <text x={x} y={y - 18} textAnchor="middle" fill={color} fontFamily={MONO} fontSize={18}>
          {label}
        </text>
      )}
    </g>
  );
};

export const Architecture: React.FC<{captions: boolean}> = ({captions}) => {
  const f = useCurrentFrame();
  const bio = ramp(f, 5, 20);
  const wires = ramp(f, sec(1), 40);
  const code = ramp(f, sec(4), 15);
  const cpu = ramp(f, sec(8), 20);
  const rep = sec(13);
  const ks = ramp(f, sec(18), 20);
  const zap = f > sec(20) ? Math.max(0, 1 - (f - sec(20)) / 40) : 0;
  const words = ['3f9a', 'c210', '7e45', '19bd', 'a6f0', '5c8e'];
  const word = words[Math.floor(Math.max(0, f - sec(8)) / 36) % words.length];
  return (
    <Scene
      label="architecture"
      showCaptions={captions}
      cues={[
        {at: 0, text: 'The BIO is four small RISC-V cores that sit directly on the GPIO pins, with a free-running 700 MHz cycle counter.'},
        {at: sec(4), text: 'One BIO core runs the mesh. The whole program is under 1 KB of C.'},
        {at: sec(8), text: 'Each round, Xous sends it a fresh random challenge, seeded by the TRNG, through a BIO FIFO.'},
        {at: sec(13), text: 'The core drives the wires, reads the far ends back, times every edge, and reports.'},
        {at: sec(18), text: 'On a confirmed anomaly, the secret in on-chip RRAM is zeroized through the isolated keystore process.'},
      ]}
    >
      <Svg>
        {/* main CPU */}
        <g opacity={cpu}>
          <Box x={110} y={300} w={430} h={300} color={C.cpu} title="Main CPU · Xous" sub="VexRiscv" top />
          {['fresh challenge / round', 'enroll fingerprint', '2-strike detector', 'zeroize'].map((s, i) => (
            <text key={s} x={150} y={450 + i * 38} fill={C.dim} fontFamily={MONO} fontSize={21}>
              • {s}
            </text>
          ))}
          <Box x={170} y={130} w={310} h={100} color={C.cpu} title="TRNG" sub="on-chip" />
          <line x1={325} y1={230} x2={325} y2={300} stroke={C.cpu} strokeWidth={2.5} />
        </g>
        <g opacity={ks}>
          <Box x={110} y={690} w={430} h={150} color={C.good} title="keystore process" sub="RRAM slot 200: secret · 201: log" glow={zap} />
          <line x1={325} y1={600} x2={325} y2={690} stroke={C.good} strokeWidth={2.5} />
          {zap > 0 && (
            <text x={570} y={780} fill={C.bad} fontFamily={MONO} fontSize={26} opacity={zap + 0.3}>
              ZEROIZE
            </text>
          )}
        </g>

        {/* FIFOs */}
        <g opacity={cpu}>
          <line x1={540} y1={400} x2={800} y2={400} stroke={C.faint} strokeWidth={3} />
          <text x={670} y={440} textAnchor="middle" fill={C.dim} fontFamily={MONO} fontSize={19}>
            FIFO2 challenge →
          </text>
          <Packet f={f} x1={540} y1={400} x2={800} y2={400} start={sec(8)} period={36} color={C.cpu} label={word} />
        </g>
        <g opacity={ramp(f, rep, 15)}>
          <line x1={800} y1={500} x2={540} y2={500} stroke={C.faint} strokeWidth={3} />
          <text x={670} y={540} textAnchor="middle" fill={C.dim} fontFamily={MONO} fontSize={19}>
            ← FIFO3 report
          </text>
          <Packet f={f} x1={800} y1={500} x2={540} y2={500} start={rep + 18} period={36} color={C.bio} />
        </g>

        {/* BIO core */}
        <g opacity={bio}>
          <Box x={800} y={220} w={380} h={580} color={C.bio} title="BIO core" sub="PicoRV32 · x31 @ 700 MHz" top glow={ramp(f, sec(13), 10) * (1 - ramp(f, sec(16), 20))} />
          <g opacity={code}>
            <rect x={850} y={640} width={280} height={70} rx={8} fill={C.bg} stroke={C.faint} />
            <text x={990} y={684} textAnchor="middle" fill={C.text} fontFamily={MONO} fontSize={22}>
              mesh.c · &lt; 1 KB
            </text>
          </g>
        </g>

        {/* pins + wire loops */}
        {[0, 1, 2, 3].map((i) => {
          const yd = 250 + i * 150;
          const ys = yd + 50;
          const xr = 1760;
          const len = 2 * (xr - 1180) + Math.PI * 25;
          const d = `M1180 ${yd} H${xr} A25 25 0 0 1 ${xr} ${ys} H1180`;
          const pulse = f > rep ? ((f - rep + i * 9) % 45) / 45 : -1;
          return (
            <g key={i}>
              <path d={d} fill="none" stroke={C.mesh} strokeWidth={3} strokeDasharray={len} strokeDashoffset={len * (1 - wires)} opacity={0.9} />
              {pulse >= 0 && <circle cx={lerp(1180, xr, pulse)} cy={yd} r={7} fill={C.mesh} />}
              <text x={1800} y={yd + 34} fill={C.dim} fontFamily={MONO} fontSize={20} opacity={wires}>
                line {i}
              </text>
            </g>
          );
        })}
        <text x={1510} y={900} textAnchor="middle" fill={C.mesh} fontFamily={SANS} fontSize={26} opacity={wires}>
          wire loops · guard traces · enclosure foil · bare pads
        </text>
      </Svg>
    </Scene>
  );
};
