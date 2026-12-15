# Video

The animated part of the submission video, written as code: each scene is a
React component that draws SVG as a function of the frame number
([Remotion](https://www.remotion.dev)), so every number on screen comes from
the repo (attack matrix, silicon logs) and the video re-renders the same way
every time.

```sh
npm install
npm run studio      # live preview, scrub the timeline
npm run render      # out/biomesh.mp4 (1920x1080, 30 fps, captions on)
npx remotion render src/index.ts BioMesh out/clean.mp4 --props='{"captions":false}'   # no captions, for voice-over
npx remotion render src/index.ts Scene8 out/silicon.mp4                              # one scene
```

Scenes (`src/Root.tsx`): title, the idea, architecture, static challenge,
edge timing, decide, attack matrix, on silicon, findings, outro. Captions are
the narration script; record a voice-over against the caption-free render, or
keep captions on.
