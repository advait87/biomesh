# Video

The explainer video is code, not a screen recording: `video/` is a
[Remotion](https://www.remotion.dev/) project (React + SVG, rendered
headless), so every number and console line on screen comes from this repo
(scene 8 replays `docs/silicon/guard-boot-touch-zeroize-overnight-soak.txt`).

```sh
cd video && npm install
npm run render                                   # out/biomesh.mp4, captions on
npx remotion render src/index.ts BioMesh out/biomesh-nocaptions.mp4 --props='{"captions":false}'
```

`video/NARRATION.md` is the voice-over script with cue times, for recording
over the caption-free render. Phone footage of the board can be cut in after
scene 8 (2:02–2:28).
