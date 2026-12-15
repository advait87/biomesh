import React from 'react';
import {useCurrentFrame} from 'remotion';
import {Box, Scene, Svg} from '../common';
import {C, MONO, SANS, ramp, sec} from '../theme';

export const Detector: React.FC<{captions: boolean}> = ({captions}) => {
  const f = useCurrentFrame();
  const rounds = [
    {k: 'n-2', s: 'ok', c: C.good},
    {k: 'n-1', s: 'ok', c: C.good},
    {k: 'n', s: 'suspect', c: C.attack},
    {k: 'n+1', s: 'TAMPER', c: C.bad},
  ];
  const zero = ramp(f, sec(4.2), 12);
  const logO = ramp(f, sec(6), 15);
  return (
    <Scene
      label="3 · decide"
      showCaptions={captions}
      cues={[
        {at: 0, text: 'One bad round is only a suspect. Two in a row confirm a tamper.'},
        {at: sec(4.2), text: 'The secret is overwritten first, then the event is written to a tamper log in RRAM that survives reboots and reflashing.'},
      ]}
    >
      <Svg>
        {rounds.map((r, i) => {
          const o = ramp(f, 10 + i * 25, 10);
          return (
            <g key={r.k} opacity={o}>
              <rect x={260 + i * 360} y={240} width={300} height={150} rx={14} fill={C.panel} stroke={r.c} strokeWidth={3} />
              <text x={410 + i * 360} y={300} textAnchor="middle" fill={C.dim} fontFamily={MONO} fontSize={24}>
                round {r.k}
              </text>
              <text x={410 + i * 360} y={350} textAnchor="middle" fill={r.c} fontFamily={SANS} fontSize={36} fontWeight={700}>
                {r.s}
              </text>
            </g>
          );
        })}
        <g opacity={ramp(f, sec(3.5), 12)}>
          <path d="M1490 390 V470 H960 V520" fill="none" stroke={C.bad} strokeWidth={3} />
        </g>
        <g>
          <rect x={660} y={520} width={600} height={150} rx={14} fill={C.panel} stroke={zero > 0.5 ? C.bad : C.good} strokeWidth={3} />
          <text x={960} y={580} textAnchor="middle" fill={C.dim} fontFamily={MONO} fontSize={22}>
            RRAM slot 200
          </text>
          <text x={960} y={630} textAnchor="middle" fill={C.good} fontFamily={MONO} fontSize={32} opacity={1 - zero}>
            vault SEALED fp=86154c28
          </text>
          <text x={960} y={630} textAnchor="middle" fill={C.bad} fontFamily={MONO} fontSize={32} fontWeight={700} opacity={zero}>
            vault EMPTY (zeroized)
          </text>
        </g>
        <g opacity={logO}>
          <rect x={560} y={720} width={800} height={110} rx={14} fill={C.panel} stroke={C.faint} strokeWidth={2} />
          <text x={960} y={765} textAnchor="middle" fill={C.dim} fontFamily={MONO} fontSize={22}>
            RRAM slot 201: tamper log
          </text>
          <text x={960} y={805} textAnchor="middle" fill={C.text} fontFamily={MONO} fontSize={26}>
            events 1 · line 0 · SlowEdge · round 19635
          </text>
        </g>
      </Svg>
    </Scene>
  );
};

const ROWS: {name: string; what: string; det: number; of: number; floor?: boolean}[] = [
  {name: 'probe +15 pF', what: '10x scope probe on a wire', det: 20, of: 20},
  {name: 'bypass', what: 'jumper across 75 % of a loop', det: 20, of: 20},
  {name: 'cut', what: 'wire severed', det: 20, of: 20},
  {name: 'short to GND', what: '', det: 20, of: 20},
  {name: 'short to 3V3', what: '', det: 20, of: 20},
  {name: 'bridge', what: 'two mesh wires shorted', det: 20, of: 20},
  {name: 'replay', what: 'cut wire fed a recording', det: 20, of: 20},
  {name: 'touch pad', what: 'finger on a bare pad (+5 / +30 pF)', det: 10, of: 10},
  {name: 'probe +5 pF', what: 'fine probe: the sensitivity floor', det: 13, of: 20, floor: true},
];

export const Matrix: React.FC<{captions: boolean}> = ({captions}) => {
  const f = useCurrentFrame();
  const fa = ramp(f, sec(13.5), 20);
  return (
    <Scene
      label="attack matrix · BIO RTL co-simulation"
      showCaptions={captions}
      cues={[
        {at: 0, text: 'To test it, the unmodified BIO RTL runs in bio-sim, co-simulated against a physical model of the wires.'},
        {at: sec(5), text: 'Every attack, on every line, on five randomly drawn meshes: caught 20 out of 20, almost always in two rounds.'},
        {at: sec(10), text: 'A faint 5 pF probe is the sensitivity floor: 13 of 20.'},
        {at: sec(13.5), text: 'And zero false alarms in 12,000 clean rounds. One command reruns all of it.'},
      ]}
    >
      <Svg>
        {ROWS.map((r, i) => {
          const y = 140 + i * 72;
          const g = ramp(f, sec(2) + i * 10, 20);
          const bw = 520 * (r.det / r.of) * g;
          const col = r.floor ? C.attack : C.mesh;
          return (
            <g key={r.name} opacity={ramp(f, sec(1.5) + i * 10, 8)}>
              <text x={150} y={y + 34} fill={C.text} fontFamily={MONO} fontSize={28}>
                {r.name}
              </text>
              <text x={150} y={y + 62} fill={C.dim} fontFamily={SANS} fontSize={19}>
                {r.what}
              </text>
              <rect x={640} y={y + 10} width={520} height={34} rx={6} fill={C.panel} />
              <rect x={640} y={y + 10} width={bw} height={34} rx={6} fill={col} opacity={0.85} />
              <text x={1180} y={y + 37} fill={col} fontFamily={MONO} fontSize={28} opacity={g}>
                {r.det}/{r.of}
              </text>
            </g>
          );
        })}
        <g opacity={fa}>
          <rect x={1350} y={330} width={460} height={300} rx={18} fill={C.panel} stroke={C.good} strokeWidth={3} />
          <text x={1580} y={460} textAnchor="middle" fill={C.good} fontFamily={SANS} fontSize={120} fontWeight={700}>
            0
          </text>
          <text x={1580} y={520} textAnchor="middle" fill={C.text} fontFamily={SANS} fontSize={30}>
            false alarms
          </text>
          <text x={1580} y={562} textAnchor="middle" fill={C.dim} fontFamily={SANS} fontSize={24}>
            in 12,000 clean armed rounds
          </text>
          <text x={1580} y={690} textAnchor="middle" fill={C.dim} fontFamily={MONO} fontSize={22}>
            $ python3 sim/attack_matrix.py
          </text>
        </g>
      </Svg>
    </Scene>
  );
};

const CONSOLE: {at: number; s: string; c?: string}[] = [
  {at: 0.5, s: '> mesh status', c: C.text},
  {at: 1.3, s: 'vault SEALED fp=7afe787b | tamper events 1', c: C.good},
  {at: 2.1, s: 'guard RUNNING (armed) round 417, armed at boot', c: C.mesh},
  {at: 11.5, s: 'MESH guard round 33000 window min=[52] max=[52]', c: C.dim},
  {at: 16.6, s: 'MESH 33402 d=56r suspect [(0, SlowEdge)]', c: C.attack},
  {at: 17.4, s: 'MESH 33403 d=56r TAMPER line=0 reason=SlowEdge', c: C.bad},
  {at: 18.2, s: 'MESH ZEROIZED vault EMPTY | tamper events 2', c: C.bad},
  {at: 20.6, s: '> mesh seal · mesh reboot', c: C.text},
  {at: 21.4, s: 'MESH guard armed at round 31 baseline=[[52, 52]]', c: C.mesh},
  {at: 22.4, s: '-- untouched overnight, 10 h 23 min --', c: C.dim},
  {at: 23.2, s: 'MESH guard round 1869000 window min=[52] max=[52] tracked=[52]', c: C.dim},
  {at: 24.0, s: '0 suspects · 0 false alarms · vault still sealed', c: C.good},
];

export const Silicon: React.FC<{captions: boolean}> = ({captions}) => {
  const f = useCurrentFrame();
  const touch = ramp(f, sec(15.5), 25) * (1 - ramp(f, sec(20), 20));
  const t = f / 30;
  // untouched reads 51-53; touched 56, 56 (docs/silicon/guard-boot-touch-zeroize-overnight-soak.txt)
  const flicker = [52, 52, 53, 52, 51, 52, 52, 53][Math.floor(f / 6) % 8];
  const count = t < 4 ? null : t < 16.6 ? flicker : t < 20.6 ? 56 : flicker;
  const pads = ['', '', '', 'RUN', 'PB1', 'GND'];
  return (
    <Scene
      label="on silicon · Dabao"
      showCaptions={captions}
      cues={[
        {at: 0, text: 'On a Dabao, the same BIO program runs under Xous. A bare board has no wires to cut, but its pads can be mesh lines.'},
        {at: sec(5.5), text: 'The BIO discharges the PB1 pad and releases it. The pad’s own rising edge clocks the core, so the edge is timestamped to within one count.'},
        {at: sec(11), text: 'With a secret sealed, a guard arms itself at every boot and leaves the console free. Untouched, the pad reads 52 counts, round after round.'},
        {at: sec(15.5), text: 'A fingertip across PB1 and ground: suspect, tamper, zeroized.'},
        {at: sec(20.5), text: 'Resealed and rebooted, it re-armed on its own, then ran 1.8 million rounds overnight with no false alarm.'},
      ]}
    >
      <Svg>
        {/* stylised Dabao */}
        <rect x={120} y={250} width={620} height={330} rx={22} fill="#123524" stroke="#1f5c3d" strokeWidth={3} />
        <rect x={330} y={330} width={180} height={150} rx={8} fill="#0c0c0c" stroke="#333" />
        <text x={420} y={412} textAnchor="middle" fill="#bbb" fontFamily={MONO} fontSize={18}>
          Baochip-1x
        </text>
        <rect x={110} y={380} width={60} height={70} rx={6} fill="#9aa4ad" />
        {pads.map((p, i) => {
          const x = 220 + i * 95;
          const hot = p === 'PB1' || p === 'GND';
          return (
            <g key={i}>
              <circle cx={x} cy={540} r={20} fill="#c9a24a" stroke={hot && touch > 0.5 ? C.bad : '#8a6d2c'} strokeWidth={hot && touch > 0.5 ? 5 : 2} />
              <circle cx={x} cy={540} r={8} fill="#123524" />
              <text x={x} y={610} textAnchor="middle" fill={p === 'RUN' ? C.attack : C.text} fontFamily={MONO} fontSize={22}>
                {p}
              </text>
            </g>
          );
        })}
        <text x={505} y={650} textAnchor="middle" fill={C.attack} fontFamily={SANS} fontSize={20}>
          (never touch RUN)
        </text>
        {/* fingertip */}
        <ellipse cx={647} cy={420 + touch * 110} rx={90} ry={60} fill="#e0ac90" stroke="#b47f63" strokeWidth={3} opacity={touch > 0 ? 0.6 : 0} />
        {/* live count */}
        {count !== null && (
          <g>
            <text x={430} y={760} textAnchor="middle" fill={C.dim} fontFamily={MONO} fontSize={24}>
              PB1 edge, x31 counts
            </text>
            <text x={430} y={860} textAnchor="middle" fill={count >= 56 ? C.bad : C.mesh} fontFamily={MONO} fontSize={110} fontWeight={700}>
              {count}
            </text>
          </g>
        )}
        {/* console */}
        <rect x={820} y={180} width={1010} height={720} rx={16} fill="#05070a" stroke={C.faint} strokeWidth={2} />
        <text x={850} y={222} fill={C.faint} fontFamily={MONO} fontSize={20}>
          Dabao console (docs/silicon/guard-boot-touch-zeroize-overnight-soak.txt)
        </text>
        {CONSOLE.filter((l) => t >= l.at).map((l, i) => (
          <text key={i} x={850} y={275 + i * 50} fill={l.c} fontFamily={MONO} fontSize={l.s.length > 52 ? 21 : 25}>
            {l.s}
          </text>
        ))}
      </Svg>
    </Scene>
  );
};
