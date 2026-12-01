import { useEffect, useRef, useState } from "react";

interface VuMeterProps {
  peakLeft: number;
  peakRight: number;
  rmsLeft: number;
  rmsRight: number;
  active: boolean;
  muted: boolean;
}

const SEGMENTS = 24;
const MIN_DB = -48;

function linearToLitSegments(level: number): number {
  if (level <= 0.0001) return 0;
  const db = 20 * Math.log10(level);
  const ratio = Math.max(0, Math.min(1, (db - MIN_DB) / (0 - MIN_DB)));
  return Math.round(ratio * SEGMENTS);
}

function segmentColor(index: number): string {
  if (index >= 21) return "#df4b4b";
  if (index >= 16) return "#d99b26";
  return "#2db867";
}

export function VuMeter({
  peakLeft,
  peakRight,
  rmsLeft,
  rmsRight,
  active,
  muted,
}: VuMeterProps) {
  const [holdLeft, setHoldLeft] = useState(0);
  const [holdRight, setHoldRight] = useState(0);
  const holdTimerL = useRef<number | null>(null);
  const holdTimerR = useRef<number | null>(null);

  const litL = active && !muted ? linearToLitSegments(Math.max(rmsLeft, peakLeft * 0.85)) : 0;
  const litR = active && !muted ? linearToLitSegments(Math.max(rmsRight, peakRight * 0.85)) : 0;
  const peakSegL = active && !muted ? linearToLitSegments(peakLeft) : 0;
  const peakSegR = active && !muted ? linearToLitSegments(peakRight) : 0;

  useEffect(() => {
    if (peakSegL >= holdLeft && peakSegL > 0) {
      setHoldLeft(peakSegL);
      if (holdTimerL.current) window.clearTimeout(holdTimerL.current);
      holdTimerL.current = window.setTimeout(() => setHoldLeft(0), 650);
    }
  }, [peakSegL, holdLeft]);

  useEffect(() => {
    if (peakSegR >= holdRight && peakSegR > 0) {
      setHoldRight(peakSegR);
      if (holdTimerR.current) window.clearTimeout(holdTimerR.current);
      holdTimerR.current = window.setTimeout(() => setHoldRight(0), 650);
    }
  }, [peakSegR, holdRight]);

  useEffect(() => {
    if (!active || muted) {
      setHoldLeft(0);
      setHoldRight(0);
    }
  }, [active, muted]);

  return (
    <div className="rounded-md border border-[#242428] bg-[#101012] px-2.5 py-2 md:px-3 md:py-2.5">
      <div className="space-y-1.5">
        <LedRow label="L" litCount={litL} holdSeg={holdLeft} />
        <LedRow label="R" litCount={litR} holdSeg={holdRight} />
      </div>
      <div className="mt-1.5 flex justify-between pl-4 font-mono text-[9px] tabular-nums text-zinc-600">
        <span>-48</span>
        <span>-24</span>
        <span>-12</span>
        <span>-6</span>
        <span>0</span>
      </div>
    </div>
  );
}

const SEGMENT_INDICES = Array.from({ length: SEGMENTS }, (_, i) => i);

function LedRow({
  label,
  litCount,
  holdSeg,
}: {
  label: string;
  litCount: number;
  holdSeg: number;
}) {
  return (
    <div className="flex items-center gap-2">
      <span className="w-2.5 font-mono text-[10px] font-semibold text-zinc-500">
        {label}
      </span>
      <div className="grid flex-1 grid-cols-24 gap-[2px]">
        {SEGMENT_INDICES.map((idx) => {
          const isLit = idx < litCount;
          const isHold = holdSeg > 0 && idx === holdSeg - 1;
          return (
            <span
              key={idx}
              className="h-2 rounded-[1px] md:h-2.5"
              style={{
                backgroundColor: isLit || isHold ? segmentColor(idx) : "#1f1f23",
                opacity: isHold && !isLit ? 0.9 : 1,
              }}
            />
          );
        })}
      </div>
    </div>
  );
}
