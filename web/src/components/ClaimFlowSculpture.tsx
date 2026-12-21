import { type CSSProperties } from "react";
import story from "../config/claim-illustration.json";

export type ClaimStage = "claims" | "policy" | "projection";

// This is a fictional teaching scene, not the ontology export or a live resolver.
export const illustratedSource = story.sources.find((source) => source.id === story.sourcePriority[0])!;

function SourceMark({ shape, x, y, size = 5 }: { shape: string; x: number; y: number; size?: number }) {
  if (shape === "diamond") return <path d={`M${x} ${y - size}l${size} ${size}l-${size} ${size}l-${size} -${size}Z`} />;
  if (shape === "square") return <rect x={x - size} y={y - size} width={size * 2} height={size * 2} rx="1" />;
  return <circle cx={x} cy={y} r={size} />;
}

/** Vessel walls are stable identity; colored contents remain attributed claims. */
export function ClaimFlowSculpture({ stage = "claims" }: { stage?: ClaimStage }) {
  const satellites = [{ x: 635, y: 100, r: 30 }, { x: 735, y: 245, r: 23 }, { x: 680, y: 425, r: 34 }, { x: 465, y: 450, r: 22 }];
  return <svg className="machine-drawing claim-drawing" viewBox="0 0 800 560" fill="none" aria-hidden="true" focusable="false" data-stage={stage}>
    <g className="vessel-edges">
      {satellites.map((node) => <path key={node.x} d={`M565 280Q${node.x - 45} ${node.y + 15} ${node.x} ${node.y}`} />)}
      <path d="M635 100Q710 120 735 245M735 245Q755 370 680 425M680 425Q580 480 465 450" />
    </g>
    {satellites.map((node) => <g className="satellite-vessel" key={node.x}>
      <circle className="vessel-halo" cx={node.x} cy={node.y} r={node.r + 10} />
      <circle className="vessel-wall" cx={node.x} cy={node.y} r={node.r} />
      <ellipse className="vessel-orbit" cx={node.x} cy={node.y} rx={node.r} ry={node.r * .35} transform={`rotate(-25 ${node.x} ${node.y})`} />
    </g>)}
    <g className="entity-vessel">
      <circle className="vessel-halo" cx="565" cy="280" r="104" />
      <circle className="vessel-wall" cx="565" cy="280" r="78" />
      <ellipse className="vessel-orbit" cx="565" cy="280" rx="78" ry="28" transform="rotate(-25 565 280)" />
      <path className="vessel-rim" d="M506 230A78 78 0 0 1 631 239" />
      <path className="vessel-slot" d="M539 264h52M539 280h52M539 296h52" />
    </g>
    {story.sources.map((source, index) => <g className="claim-source" data-source={source.id} key={source.id} style={{ "--source-color": `var(--${source.color})` } as CSSProperties}>
      <path className="claim-track" d={`M100 ${source.y}C215 ${source.y} 230 280 340 280`} />
      <path className="claim-travel" pathLength="1" d={`M100 ${source.y}C215 ${source.y} 230 280 340 280`} />
      <circle className="source-halo" cx="100" cy={source.y} r="24" />
      <g className="source-mark"><SourceMark shape={source.shape} x={100} y={source.y} size={7} /></g>
      <g className="retained-claim"><SourceMark shape={source.shape} x={340 + (index - (story.sources.length - 1) / 2) * 18} y={340} size={4} /></g>
    </g>)}
    <g className="arbitration-gate">
      <circle className="gate-halo" cx="340" cy="280" r="29" />
      <path className="gate-wall" d="M340 259l18 10v22l-18 10-18-10v-22Z" />
      <path className="gate-rule" d="M333 273h14M333 280h14M333 287h14" />
    </g>
    <g className="selected-claim" style={{ "--source-color": `var(--${illustratedSource.color})` } as CSSProperties}>
      <path className="projection-track" d="M359 280H539" />
      <path className="projection-travel" pathLength="1" d="M359 280H539" />
      <g className="gate-selection"><SourceMark shape={illustratedSource.shape} x={380} y={280} size={5} /></g>
      <g className="projected-content">
        <circle className="content-halo" cx="565" cy="280" r="32" />
        <path className="content-value" d="M549 280h38" />
        <SourceMark shape={illustratedSource.shape} x={539} y={280} size={5} />
      </g>
    </g>
  </svg>;
}
