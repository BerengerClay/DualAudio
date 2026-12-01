import { AlertTriangle } from "lucide-react";
import { Header } from "./components/Header";
import { ChannelCard } from "./components/ChannelCard";
import { useAudioRouter } from "./hooks/useAudioRouter";

export function App() {
  const {
    devices,
    primaryDevice,
    hasSecondDevice,
    isRouting,
    isLoadingDevices,
    isSwitchingDevice,
    isToggling,
    canStart,
    error,
    levels,
    primaryVolume,
    primaryMuted,
    mirrorDeviceId,
    mirrorVolume,
    mirrorMuted,
    mirrorDelayMs,
    linkVolumes,
    refreshDevices,
    toggleRouting,
    setPrimaryDevice,
    setMirrorDevice,
    setPrimaryVolume,
    setPrimaryMute,
    setMirrorVolume,
    setMirrorMute,
    setMirrorDelay,
    toggleLinkVolumes,
  } = useAudioRouter();

  const warningText =
    error ??
    (!hasSecondDevice && devices.length > 0
      ? "Connectez un second périphérique audio pour activer la sortie miroir."
      : null);

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-[#141416] text-zinc-100">
      <Header
        isRouting={isRouting}
        isLoadingDevices={isLoadingDevices}
        isToggling={isToggling}
        canStart={canStart}
        linkVolumes={linkVolumes}
        onToggleRouting={toggleRouting}
        onRefreshDevices={refreshDevices}
        onToggleLinkVolumes={toggleLinkVolumes}
      />

      <main className="app-scroll flex flex-1 overflow-y-auto px-4 py-4 sm:px-6 md:px-8">
        <div className="m-auto flex w-full max-w-[980px] flex-col gap-3 md:gap-4">
          {warningText && (
            <div className="flex items-center gap-2 rounded-md border border-[#594420] bg-[#241d12] px-3 py-1.5 text-xs text-amber-200">
              <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-amber-400" />
              <span className="truncate">{warningText}</span>
            </div>
          )}

          <div className="grid w-full grid-cols-1 items-stretch gap-3.5 sm:grid-cols-2 md:gap-5">
            <ChannelCard
              mode="primary"
              selectedDeviceId={primaryDevice?.id ?? ""}
              otherDeviceId={mirrorDeviceId}
              devices={devices}
              volume={primaryVolume}
              muted={primaryMuted}
              isRouting={isRouting}
              isSwitching={isSwitchingDevice}
              peakLeft={levels.peakALeft}
              peakRight={levels.peakARight}
              rmsLeft={levels.rmsALeft}
              rmsRight={levels.rmsARight}
              onDeviceChange={(id) => void setPrimaryDevice(id)}
              onVolumeChange={setPrimaryVolume}
              onMuteToggle={() => setPrimaryMute(!primaryMuted)}
            />

            <ChannelCard
              mode="mirror"
              selectedDeviceId={mirrorDeviceId}
              otherDeviceId={primaryDevice?.id ?? ""}
              devices={devices}
              volume={mirrorVolume}
              muted={mirrorMuted}
              delayMs={mirrorDelayMs}
              isRouting={isRouting}
              isSwitching={isSwitchingDevice}
              peakLeft={levels.peakBLeft}
              peakRight={levels.peakBRight}
              rmsLeft={levels.rmsBLeft}
              rmsRight={levels.rmsBRight}
              onDeviceChange={(id) => void setMirrorDevice(id)}
              onVolumeChange={setMirrorVolume}
              onMuteToggle={() => setMirrorMute(!mirrorMuted)}
              onDelayChange={setMirrorDelay}
            />
          </div>
        </div>
      </main>

      <footer className="shrink-0 border-t border-[#26262a] bg-[#161619] px-4 py-1.5 text-[11px] text-zinc-500 sm:px-6 md:px-8">
        <div className="mx-auto flex w-full max-w-[980px] items-center justify-between gap-3">
          <span className="truncate">Sortie Windows native</span>
          <span className="shrink-0 truncate">
            {linkVolumes ? "Clavier → Principale + Miroir" : "Clavier → Principale"}
          </span>
        </div>
      </footer>
    </div>
  );
}

export default App;
