// Run from the project root: node --expose-gc scripts/profile-timeline.mjs
// Static React rendering only. No browser layout, canvas paint, GPU or audio.
import { createServer } from "vite";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createHash } from "node:crypto";
import assert from "node:assert/strict";

assert(global.gc, "Run node with --expose-gc");
const server = await createServer({
  configFile: false,
  server: { middlewareMode: true, hmr: false, watch: null },
  optimizeDeps: { noDiscovery: true },
  plugins: [{
    name: "fixed-viewport",
    enforce: "pre",
    transform(code, id) {
      if (!id.endsWith("/components/TimelinePanel.tsx")) return;
      // No ResizeObserver or wheel events in the server renderer. Set only
      // the initial React measurements, never the geometry or drawing code.
      const viewport = "[viewportWidth, setViewportWidth] = useState(0)";
      const zoom = "[pixelsPerBeat, setPixelsPerBeat] = useState(16)";
      assert(code.includes(viewport) && code.includes(zoom));
      return code.replace(viewport, viewport.replace("(0)", "(1024)"))
        .replace(zoom, zoom.replace("(16)", "(80)"));
    },
  }],
});

try {
  const { TimelinePanel } = await server.ssrLoadModule("/src/components/TimelinePanel.tsx");
  const { createLiveTransport } = await server.ssrLoadModule("/src/lib/liveTransport.ts");
  const { volumeShapeNodes, panShapeNodes } = await server.ssrLoadModule("/src/lib/automationShapes.ts");
  const transport = { status: "paused", positionBeat: 512.8, meterLeft: 0, meterRight: 0, meterOverload: false, meterReduction: false };
  const liveTransport = createLiveTransport(transport);
  const data = Array.from({ length: 16384 }, (_, i) => Math.sin(i * 0.01));
  const waveform = { leftMin: data, leftMax: data, leftRms: data, rightMin: data, rightMax: data, rightRms: data };
  const clip = {
    id: 1, libraryTrackId: 1, lane: 0, fileName: "Loop", filePath: "loop.wav",
    anchorBeat: 0, tempoAnchorBeat: 0, bpm: 120, tempoMatchingEnabled: true, firstBeatMs: 0,
    preRollBeats: 0, durationBeats: 0.5, visualStartBeat: 0, visualEndBeat: 1024,
    looping: true, loopLeadBeats: 0, loopTailBeats: 1023.5, trimStartBeats: 0, trimEndBeats: 63.5,
    stem: "full", waveform,
  };
  const timeline = {
    projectBpm: 120, tempoPoints: [], clips: [clip], lanes: [0, 1, 2, 3].map(lane => ({ lane })),
    filterNodes: [], reverbNodes: [], flangerNodes: [], bitcrushNodes: [], delayNodes: [],
    volumeNodes: [], panNodes: [], drawGroups: [],
  };
  for (let start = 0; start < 1024; start += 4) {
    for (const kind of ["volume", "pan"]) {
      const id = timeline.drawGroups.length + 1;
      const end = start + 3.5;
      const shape = ["sine", "step", "triangle"][Math.floor(start / 4) % 3];
      timeline.drawGroups.push({ id, lane: 0, kind, startBeat: start, endBeat: end, period: 0.5, shape });
      const nodes = kind === "volume" ? timeline.volumeNodes : timeline.panNodes;
      const points = kind === "volume"
        ? volumeShapeNodes(start, end, -4, -18, shape, 0.5)
        : panShapeNodes(start, end, 0.85, shape, 0.5);
      for (const point of points) nodes.push({ id: nodes.length + 1, lane: 0, drawGroupId: id, ...point });
    }
  }
  const render = () => renderToStaticMarkup(createElement(TimelinePanel, {
    timeline, transport, liveTransport, livePasses: [], libraryPointerDrag: null, selectedLane: 0,
  }));
  const html = render();
  const paths = html.match(/<svg class="(?:volume|pan)-automation-lines".*?<\/svg>/gs);
  const tiles = html.match(/<div class="clip-waveform-turn[^"]*"[^>]*><canvas .*?<\/canvas><\/div>/gs);
  assert.equal(paths?.length, 2);
  assert.equal(tiles?.length, 39);
  const digest = (values) => createHash("sha256").update(values.join("")).digest("hex").slice(0, 16);
  const ms = [], heap = [];
  for (let i = 0; i < 11; i++) {
    global.gc();
    const before = process.memoryUsage().heapUsed;
    const start = performance.now();
    const result = render();
    ms.push(performance.now() - start);
    heap.push(process.memoryUsage().heapUsed - before);
    assert.equal(result.length, html.length);
  }
  const median = (values) => values.sort((a, b) => a - b)[Math.floor(values.length / 2)];
  console.log({
    groups: timeline.drawGroups.length, nodes: timeline.volumeNodes.length + timeline.panNodes.length,
    turns: html.match(/class="clip-waveform-turn\b/g).length, canvas: tiles.length,
    canvasMarkup: digest(tiles), automationMarkup: digest(paths), htmlBytes: Buffer.byteLength(html),
    medianMs: median(ms), medianHeapDeltaMiB: median(heap) / 1048576,
  });
} finally {
  await server.close();
}
