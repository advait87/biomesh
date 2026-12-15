import React from 'react';
import {Composition, Series} from 'remotion';
import {Architecture} from './scenes/Architecture';
import {Challenge} from './scenes/Challenge';
import {Problem, Title} from './scenes/Intro';
import {Findings, Outro} from './scenes/Outro';
import {LIVE_SECONDS, LiveDemo} from './scenes/LiveDemo';
import {Detector, Matrix, Silicon} from './scenes/Results';
import {Timing} from './scenes/Timing';
import {FPS, H, W, sec} from './theme';

type Props = {captions: boolean};

// Scene order and lengths. Narration cues live inside each scene.
const SCENES: [React.FC<Props>, number][] = [
  [Title, sec(6)],
  [Problem, sec(16)],
  [Architecture, sec(23)],
  [Challenge, sec(22)],
  [Timing, sec(27)],
  [Detector, sec(10)],
  [Matrix, sec(18)],
  [Silicon, sec(26)],
  [Findings, sec(19)],
  [Outro, sec(7)],
];

const Main: React.FC<Props> = (props) => (
  <Series>
    {SCENES.map(([S, d], i) => (
      <Series.Sequence key={i} durationInFrames={d}>
        <S {...props} />
      </Series.Sequence>
    ))}
  </Series>
);

export const Root: React.FC = () => (
  <>
    <Composition
      id="BioMesh"
      component={Main}
      durationInFrames={SCENES.reduce((a, [, d]) => a + d, 0)}
      fps={FPS}
      width={W}
      height={H}
      defaultProps={{captions: true}}
    />
    {/* phone footage (public/live.mp4, not in git); spliced in after Silicon */}
    <Composition id="LiveDemo" component={LiveDemo} durationInFrames={sec(LIVE_SECONDS)} fps={FPS} width={W} height={H} />
    {SCENES.map(([S, d], i) => (
      <Composition key={i} id={`Scene${i + 1}`} component={S} durationInFrames={d} fps={FPS} width={W} height={H} defaultProps={{captions: true}} />
    ))}
  </>
);
