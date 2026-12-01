import { useState } from "react";
import { ChevronDown, ChevronUp, Volume2, VolumeX } from "lucide-react";
import type { AudioDeviceInfo } from "../types/audio";
import { VuMeter } from "./VuMeter";

interface ChannelCardProps {
  mode: "primary" | "mirror";
  selectedDeviceId: string;
  otherDeviceId: string;
  devices: AudioDeviceInfo[];
  volume: number;
  muted: boolean;
  delayMs?: number;
  isRouting: boolean;
  isSwitching?: boolean;
  peakLeft: number;
  peakRight: number;
  rmsLeft: number;
  rmsRight: number;
  onDeviceChange: (deviceId: string) => void;
  onVolumeChange: (volume: number) => void;
  onMuteToggle: () => void;
  onDelayChange?: (delayMs: number) => void;
}

function formatVolumeDb(volume: number, muted: boolean, linearWindows: boolean): string {
  if (muted || volume <= 0.001) return "-∞ dB";
  const gain = linearWindows ? volume : Math.pow(volume, 3);
  const db = 20 * Math.log10(gain);
  const sign = db > 0.05 ? "+" : "";
  return `${sign}${db.toFixed(1)} dB`;
}

export function ChannelCard({
  mode,
  selectedDeviceId,
  otherDeviceId,
  devices,
  volume,
  muted,
  delayMs = 0,
  isRouting,
  isSwitching = false,
  peakLeft,
  peakRight,
  rmsLeft,
  rmsRight,
  onDeviceChange,
  onVolumeChange,
  onMuteToggle,
  onDelayChange,
}: ChannelCardProps) {
  const [delayExpanded, setDelayExpanded] = useState(false);

  const isPrimary = mode === "primary";
  const maxVolume = isPrimary ? 1.0 : 1.5;

  const activeDevice = devices.find((d) => d.id === selectedDeviceId) ?? null;

  const volumePercent = Math.round(volume * 100);
  const volumeRatioPct = (volume / maxVolume) * 100;
  const delayRatioPct = (delayMs / 300) * 100;
  const trackFill = muted ? "#4a4a52" : "#d4d4d8";
  const selectId = isPrimary ? "device-select-primary" : "device-select-mirror";

  return (
    <section
      className={`flex flex-col justify-between rounded-lg border bg-[#1b1b1e] p-3.5 transition-colors md:p-5 ${
        isRouting ? "border-[#3a3a42]" : "border-[#2a2a2f]"
      }`}
    >
      <div className="space-y-3 md:space-y-4">
        {/* Module header */}
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <span className="font-mono text-[11px] font-semibold text-zinc-500">
              {isPrimary ? "01" : "02"}
            </span>
            <h2 className="text-[13px] font-semibold text-zinc-100 md:text-sm">
              {isPrimary ? "Principale" : "Miroir"}
            </h2>
          </div>

          <div className="flex items-center gap-1.5">
            {isPrimary && (
              <span className="rounded border border-[#26262b] bg-[#121214] px-1.5 py-0.5 text-[10px] font-medium text-zinc-400">
                Windows
              </span>
            )}
            {activeDevice && (
              <span className="rounded border border-[#26262b] bg-[#121214] px-1.5 py-0.5 font-mono text-[10px] tabular-nums text-zinc-400">
                {(activeDevice.sampleRate / 1000).toFixed(
                  activeDevice.sampleRate % 1000 === 0 ? 0 : 1,
                )}{" "}
                kHz
                {!isPrimary && activeDevice.sampleRate !== 48000 ? " · SRC" : ""}
              </span>
            )}
          </div>
        </div>

        {/* Device selector (interactive at all times, including while routing) */}
        <div>
          <label
            htmlFor={selectId}
            className="mb-1 block text-[11px] font-medium text-zinc-400"
          >
            {isPrimary ? "Sortie par défaut Windows" : "Périphérique miroir"}
          </label>

          <select
            id={selectId}
            value={selectedDeviceId}
            disabled={isSwitching || devices.length === 0}
            onChange={(e) => onDeviceChange(e.target.value)}
            title={
              isPrimary
                ? "Changer la sortie par défaut Windows (actif immédiatement)"
                : "Changer le périphérique miroir (actif immédiatement)"
            }
            className="h-8 w-full truncate rounded-md border border-[#2c2c31] bg-[#121214] px-2 text-xs text-zinc-100 transition focus:border-[#52525b] focus:outline-none disabled:cursor-wait disabled:opacity-60 md:h-9 md:text-[13px]"
          >
            {devices.length === 0 ? (
              <option value="">Aucun périphérique détecté</option>
            ) : (
              <>
                {!selectedDeviceId && (
                  <option value="">Sélectionner une sortie...</option>
                )}
                {devices.map((device) => {
                  const isOther = Boolean(otherDeviceId) && device.id === otherDeviceId;
                  const canSwap = Boolean(selectedDeviceId) && isOther;
                  const suffix = isOther
                    ? isPrimary
                      ? " — Inverser avec Miroir"
                      : " — Inverser avec Principale"
                    : "";
                  return (
                    <option
                      key={device.id}
                      value={device.id}
                      disabled={isOther && !canSwap}
                    >
                      {device.name}
                      {suffix}
                    </option>
                  );
                })}
              </>
            )}
          </select>
        </div>

        {/* Segmented LED VU Meter */}
        <VuMeter
          peakLeft={peakLeft}
          peakRight={peakRight}
          rmsLeft={rmsLeft}
          rmsRight={rmsRight}
          active={isRouting}
          muted={muted}
        />

        {/* Volume fader & Mute */}
        <div className="space-y-1.5 md:space-y-2">
          <div className="flex items-center justify-between">
            <span className="text-[11px] font-medium text-zinc-400">Volume</span>
            <div className="flex items-center gap-2 font-mono text-xs tabular-nums">
              <span className={muted ? "text-[#ef6a6a]" : "text-zinc-200"}>
                {muted ? "MUTE" : `${volumePercent}%`}
              </span>
              <span className="text-[11px] text-zinc-500">
                {formatVolumeDb(volume, muted, isPrimary)}
              </span>
            </div>
          </div>

          <div className="flex items-center gap-2.5">
            <button
              type="button"
              onClick={onMuteToggle}
              title={muted ? "Réactiver le son" : "Couper le son"}
              className={`flex h-8 w-8 shrink-0 items-center justify-center rounded-md border transition cursor-pointer md:h-9 md:w-9 ${
                muted
                  ? "border-[#7d3035] bg-[#471f22] text-[#f89b9e] hover:bg-[#542529]"
                  : "border-[#303036] bg-[#232328] text-zinc-300 hover:border-[#42424a] hover:text-white"
              }`}
            >
              {muted ? (
                <VolumeX className="h-3.5 w-3.5" />
              ) : (
                <Volume2 className="h-3.5 w-3.5" />
              )}
            </button>

            <div className="relative flex flex-1 items-center">
              {!isPrimary && (
                <div
                  className="pointer-events-none absolute top-1/2 h-3.5 w-px -translate-y-1/2 bg-zinc-500/70"
                  style={{ left: "66.667%" }}
                />
              )}
              <input
                type="range"
                min={0}
                max={maxVolume}
                step={0.01}
                value={volume}
                onChange={(e) => onVolumeChange(parseFloat(e.target.value))}
                onDoubleClick={() => onVolumeChange(1.0)}
                aria-label={
                  isPrimary ? "Volume sortie principale" : "Volume sortie miroir"
                }
                className="mixer-fader w-full"
                style={{
                  background: `linear-gradient(to right, ${trackFill} ${volumeRatioPct}%, #101012 ${volumeRatioPct}%)`,
                  borderRadius: "3px",
                  height: "6px",
                }}
              />
            </div>
          </div>
        </div>
      </div>

      {/* Bottom delay / direct indicator */}
      <div className="mt-3 border-t border-[#27272c] pt-2.5 md:mt-4 md:pt-3">
        {isPrimary ? (
          <div className="flex items-center justify-between text-[11px] text-zinc-500">
            <span>Sortie directe Windows</span>
            <span className="font-mono tabular-nums text-zinc-400">0 ms</span>
          </div>
        ) : (
          <>
            <button
              type="button"
              onClick={() => setDelayExpanded((v) => !v)}
              className="flex w-full items-center justify-between text-left text-[11px] text-zinc-400 transition hover:text-zinc-200 cursor-pointer"
            >
              <span>Délai</span>
              <span className="inline-flex items-center gap-1 font-mono text-[11px] tabular-nums text-zinc-300">
                <span>{delayMs} ms</span>
                {delayExpanded ? (
                  <ChevronUp className="h-3.5 w-3.5 text-zinc-500" />
                ) : (
                  <ChevronDown className="h-3.5 w-3.5 text-zinc-500" />
                )}
              </span>
            </button>

            {delayExpanded && (
              <div className="mt-2 flex items-center gap-1.5 md:gap-2">
                <button
                  type="button"
                  onClick={() => onDelayChange?.(delayMs - 5)}
                  className="rounded border border-[#2f2f35] bg-[#222227] px-1.5 py-0.5 font-mono text-[10px] text-zinc-300 hover:bg-[#2a2a30] cursor-pointer"
                >
                  -5
                </button>
                <input
                  type="range"
                  min={0}
                  max={300}
                  step={1}
                  value={delayMs}
                  onChange={(e) => onDelayChange?.(parseInt(e.target.value, 10))}
                  aria-label="Délai sortie miroir en ms"
                  className="mixer-fader mixer-fader-sm flex-1"
                  style={{
                    background: `linear-gradient(to right, #d4d4d8 ${delayRatioPct}%, #101012 ${delayRatioPct}%)`,
                    borderRadius: "2px",
                    height: "4px",
                  }}
                />
                <button
                  type="button"
                  onClick={() => onDelayChange?.(delayMs + 5)}
                  className="rounded border border-[#2f2f35] bg-[#222227] px-1.5 py-0.5 font-mono text-[10px] text-zinc-300 hover:bg-[#2a2a30] cursor-pointer"
                >
                  +5
                </button>
                <button
                  type="button"
                  onClick={() => onDelayChange?.(0)}
                  className="rounded border border-[#2f2f35] bg-[#161619] px-1.5 py-0.5 font-mono text-[10px] text-zinc-400 hover:text-zinc-200 cursor-pointer"
                >
                  0
                </button>
              </div>
            )}
          </>
        )}
      </div>
    </section>
  );
}
