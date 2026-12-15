import {Easing, interpolate} from 'remotion';

export const FPS = 30;
export const W = 1920;
export const H = 1080;

export const C = {
  bg: '#0a0e14',
  panel: '#121821',
  grid: '#1b2430',
  text: '#e6edf3',
  dim: '#8b98a5',
  faint: '#3a4654',
  mesh: '#2dd4bf', // mesh wires, healthy
  bio: '#60a5fa', // BIO core
  cpu: '#a78bfa', // main CPU / Xous
  attack: '#f59e0b', // attacker action
  bad: '#f43f5e', // tamper / mismatch
  good: '#22c55e',
};

export const SANS = '"SF Pro Display", "Helvetica Neue", Helvetica, Arial, sans-serif';
export const MONO = '"SF Mono", Menlo, Monaco, monospace';

const clamp = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;

/** 0 -> 1 between frames [a, a + d], eased. */
export const ramp = (f: number, a: number, d = 15, ease = Easing.out(Easing.cubic)) =>
  interpolate(f, [a, a + d], [0, 1], {...clamp, easing: ease});

/** 1 while inside [a, b], fading in and out over `d` frames. */
export const window = (f: number, a: number, b: number, d = 12) =>
  Math.min(ramp(f, a, d), 1 - ramp(f, b - d, d));

export const lerp = (a: number, b: number, t: number) => a + (b - a) * t;

export const sec = (s: number) => Math.round(s * FPS);
