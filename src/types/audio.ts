export interface AudioDeviceInfo {
  id: string;
  name: string;
  sampleRate: number;
  isDefault: boolean;
}

export interface AudioLevels {
  peakALeft: number;
  peakARight: number;
  peakBLeft: number;
  peakBRight: number;
  rmsALeft: number;
  rmsARight: number;
  rmsBLeft: number;
  rmsBRight: number;
  isRouting: boolean;
}

export interface RoutingStatus {
  isRouting: boolean;
  primaryDeviceId: string | null;
  primaryDeviceName: string | null;
  mirrorDeviceId: string | null;
  linkVolumes: boolean;
}

export interface ChannelParamsSnapshot {
  volumeA: number;
  volumeB: number;
  muteA: boolean;
  muteB: boolean;
  delayMsA: number;
  delayMsB: number;
}

export interface PersistedSettings {
  mirrorDeviceId: string;
  mirrorVolume: number;
  mirrorMuted: boolean;
  mirrorDelayMs: number;
  linkVolumes: boolean;
}
