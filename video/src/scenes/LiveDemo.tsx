import React from 'react';
import {AbsoluteFill, OffthreadVideo, staticFile, useCurrentFrame} from 'remotion';
import {Captions} from '../common';
import {C, MONO, SANS, sec} from '../theme';

// Unedited phone footage of the Dabao (public/live.mp4, sound removed), framed
// so the banner and captions never cover the console text. Opens the video.
const TOP = 96;
const BOTTOM = 150;
export const LIVE_SECONDS = 36;

export const LiveDemo: React.FC = () => {
  const f = useCurrentFrame();
  const blink = Math.floor(f / 20) % 2 === 0 ? 1 : 0.35;
  const videoH = 1080 - TOP - BOTTOM;
  return (
    <AbsoluteFill style={{backgroundColor: C.bg}}>
      <div
        style={{
          position: 'absolute',
          top: TOP,
          left: (1920 - (videoH * 16) / 9) / 2,
          width: (videoH * 16) / 9,
          height: videoH,
        }}
      >
        <OffthreadVideo src={staticFile('live.mp4')} muted style={{width: '100%', height: '100%'}} />
      </div>
      <div
        style={{
          position: 'absolute',
          top: 0,
          left: 0,
          right: 0,
          height: TOP,
          display: 'flex',
          alignItems: 'center',
          gap: 22,
          paddingLeft: 60,
          fontFamily: SANS,
          color: C.text,
        }}
      >
        <div style={{width: 22, height: 22, borderRadius: 11, backgroundColor: C.bad, opacity: blink}} />
        <div style={{fontSize: 40, fontWeight: 700, letterSpacing: 2, color: C.bad}}>LIVE DEMO</div>
        <div style={{fontSize: 26, color: C.dim, fontFamily: MONO}}>real Dabao board · firmware v1.0 · unedited</div>
        <div style={{marginLeft: 'auto', marginRight: 60, fontSize: 24, color: C.attack}}>
          Sorry, no audio: filmed at the airport with the deadline close 😭
        </div>
      </div>
      <Captions
        cues={[
          {at: 0, text: 'BIO Tamper Mesh, live on a Dabao: a secret is sealed in RRAM and the BIO mesh guard armed itself at boot.'},
          {at: sec(3.5), text: 'The guard times the PB1 pad’s edge every round: a steady 52 counts.'},
          {at: sec(6), text: 'Now a fingertip across the PB1 and GND pads, at the front edge of the board.'},
          {at: sec(11.5), text: 'Skin adds capacitance, so the pad’s rising edge arrives later.'},
          {at: sec(16.5), text: '57 counts on two rounds in a row: TAMPER → the secret in RRAM is wiped and the wipe verified.'},
          {at: sec(21), text: 'Vault EMPTY. The tamper event stays in a log that survives reboot and reflash.'},
          {at: sec(24), text: 'Resealed with a fresh TRNG secret: guarded again from the next boot.'},
        ]}
      />
    </AbsoluteFill>
  );
};
