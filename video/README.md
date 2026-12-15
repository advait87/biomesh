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

## Live demo segment

`LiveDemo` frames unedited phone footage of the board (`public/live.mp4`, not
in git) with a banner and captions. The submitted video is the explainer with
that segment spliced in after the silicon scene:

```sh
npx remotion render src/index.ts LiveDemo out/live-demo.mp4
cd out && ffmpeg -i biomesh.mp4 -i live-demo.mp4 -filter_complex \
  "[0:v]trim=0:148,setpts=PTS-STARTPTS[a];[1:v]setpts=PTS-STARTPTS[b];[0:v]trim=148:174,setpts=PTS-STARTPTS[c];[a][b][c]concat=n=3:v=1:a=0[v]" \
  -map "[v]" -c:v libx264 -crf 20 -pix_fmt yuv420p biomesh-final.mp4
```
