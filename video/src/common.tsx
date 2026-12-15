import React from 'react';
import {AbsoluteFill, useCurrentFrame, useVideoConfig} from 'remotion';
import {C, MONO, SANS, ramp} from './theme';

/** A caption cue: text shown from frame `at` until the next cue (scene-relative). */
export type Cue = {at: number; text: string};

export const Captions: React.FC<{cues: Cue[]}> = ({cues}) => {
  const f = useCurrentFrame();
  const {durationInFrames} = useVideoConfig();
  const i = cues.findIndex((c, k) => f >= c.at && f < (cues[k + 1]?.at ?? durationInFrames));
  if (i < 0) return null;
  const cue = cues[i];
  const end = cues[i + 1]?.at ?? durationInFrames;
  const o = Math.min(ramp(f, cue.at, 8), 1 - ramp(f, end - 8, 8));
  return (
    <div
      style={{
        position: 'absolute',
        left: 160,
        right: 160,
        bottom: 46,
        textAlign: 'center',
        fontFamily: SANS,
        fontSize: 34,
        lineHeight: 1.35,
        color: C.text,
        opacity: o,
        textShadow: '0 2px 12px rgba(0,0,0,0.9)',
      }}
    >
      {cue.text}
    </div>
  );
};

export const Scene: React.FC<{
  label?: string;
  cues?: Cue[];
  showCaptions: boolean;
  children: React.ReactNode;
}> = ({label, cues, showCaptions, children}) => {
  const f = useCurrentFrame();
  const {durationInFrames} = useVideoConfig();
  const o = Math.min(ramp(f, 0, 10), 1 - ramp(f, durationInFrames - 10, 10));
  return (
    <AbsoluteFill style={{background: C.bg, opacity: o}}>
      <svg width="100%" height="100%" style={{position: 'absolute'}}>
        <defs>
          <pattern id="grid" width="48" height="48" patternUnits="userSpaceOnUse">
            <path d="M48 0H0V48" fill="none" stroke={C.grid} strokeWidth="1" />
          </pattern>
        </defs>
        <rect width="100%" height="100%" fill="url(#grid)" opacity={0.55} />
      </svg>
      {label && (
        <div
          style={{
            position: 'absolute',
            left: 64,
            top: 44,
            fontFamily: MONO,
            fontSize: 22,
            letterSpacing: 3,
            color: C.dim,
            textTransform: 'uppercase',
          }}
        >
          {label}
        </div>
      )}
      {children}
      {showCaptions && cues && <Captions cues={cues} />}
    </AbsoluteFill>
  );
};

/** Rounded box with a title, in SVG coordinates. */
export const Box: React.FC<{
  x: number;
  y: number;
  w: number;
  h: number;
  color: string;
  title: string;
  sub?: string;
  opacity?: number;
  glow?: number;
  /** put the title at the top instead of centred (for boxes with content) */
  top?: boolean;
}> = ({x, y, w, h, color, title, sub, opacity = 1, glow = 0, top = false}) => (
  <g opacity={opacity}>
    {glow > 0 && (
      <rect x={x - 6} y={y - 6} width={w + 12} height={h + 12} rx={18} fill="none" stroke={color} strokeWidth={3} opacity={glow * 0.6} />
    )}
    <rect x={x} y={y} width={w} height={h} rx={14} fill={C.panel} stroke={color} strokeWidth={2.5} />
    <text x={x + w / 2} y={top ? y + 52 : y + (sub ? h / 2 - 6 : h / 2 + 10)} textAnchor="middle" fill={C.text} fontFamily={SANS} fontSize={28} fontWeight={600}>
      {title}
    </text>
    {sub && (
      <text x={x + w / 2} y={top ? y + 86 : y + h / 2 + 28} textAnchor="middle" fill={color} fontFamily={MONO} fontSize={19}>
        {sub}
      </text>
    )}
  </g>
);

/** Text that types itself out, one character every `cps`-rate step. */
export const typed = (s: string, f: number, start: number, cps = 40, fps = 30) => {
  const n = Math.max(0, Math.floor(((f - start) * cps) / fps));
  return s.slice(0, n);
};

export const Svg: React.FC<{children: React.ReactNode}> = ({children}) => (
  <svg width={1920} height={1080} viewBox="0 0 1920 1080" style={{position: 'absolute', left: 0, top: 0}}>
    {children}
  </svg>
);
