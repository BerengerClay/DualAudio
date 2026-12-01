import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  AudioDeviceInfo,
  AudioLevels,
  ChannelParamsSnapshot,
  PersistedSettings,
  RoutingStatus,
} from "../types/audio";

const STORAGE_KEY = "dualaudio_mode1_v1";

const DEFAULT_PERSISTED: PersistedSettings = {
  mirrorDeviceId: "",
  mirrorVolume: 1.0,
  mirrorMuted: false,
  mirrorDelayMs: 0,
  linkVolumes: true,
};

const EMPTY_LEVELS: AudioLevels = {
  peakALeft: 0,
  peakARight: 0,
  peakBLeft: 0,
  peakBRight: 0,
  rmsALeft: 0,
  rmsARight: 0,
  rmsBLeft: 0,
  rmsBRight: 0,
  isRouting: false,
};

function loadSettings(): PersistedSettings {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_PERSISTED;
    const parsed = JSON.parse(raw) as Partial<PersistedSettings>;
    return {
      mirrorDeviceId: typeof parsed.mirrorDeviceId === "string" ? parsed.mirrorDeviceId : "",
      mirrorVolume:
        typeof parsed.mirrorVolume === "number" && Number.isFinite(parsed.mirrorVolume)
          ? Math.min(1.5, Math.max(0, parsed.mirrorVolume))
          : 1.0,
      mirrorMuted: Boolean(parsed.mirrorMuted),
      mirrorDelayMs:
        typeof parsed.mirrorDelayMs === "number" && Number.isFinite(parsed.mirrorDelayMs)
          ? Math.min(300, Math.max(0, Math.round(parsed.mirrorDelayMs)))
          : 0,
      linkVolumes: typeof parsed.linkVolumes === "boolean" ? parsed.linkVolumes : true,
    };
  } catch {
    return DEFAULT_PERSISTED;
  }
}

export function useAudioRouter() {
  const [settings, setSettings] = useState<PersistedSettings>(() => loadSettings());
  const [primaryVolume, setPrimaryVolumeState] = useState<number>(1.0);
  const [primaryMuted, setPrimaryMutedState] = useState<boolean>(false);
  const [devices, setDevices] = useState<AudioDeviceInfo[]>([]);
  const [isRouting, setIsRouting] = useState(false);
  const [isLoadingDevices, setIsLoadingDevices] = useState(false);
  const [isSwitchingDevice, setIsSwitchingDevice] = useState(false);
  const [isToggling, setIsToggling] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [levels, setLevels] = useState<AudioLevels>(EMPTY_LEVELS);
  const initialSyncDone = useRef(false);

  useEffect(() => {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
    } catch {
      // Ignore storage quota errors.
    }
  }, [settings]);

  const syncMirrorParamsToBackend = useCallback((s: PersistedSettings) => {
    void invoke("set_channel_volume", { channel: "B", volume: s.mirrorVolume });
    void invoke("set_channel_mute", { channel: "B", muted: s.mirrorMuted });
    void invoke("set_channel_delay", { delayMs: s.mirrorDelayMs });
    void invoke("set_link_volumes", { linked: s.linkVolumes });
  }, []);

  const refreshDevices = useCallback(async () => {
    setIsLoadingDevices(true);
    try {
      const [list, primaryState] = await Promise.all([
        invoke<AudioDeviceInfo[]>("list_output_devices"),
        invoke<[number, boolean]>("get_primary_volume").catch(() => null),
      ]);

      setDevices(list);
      if (primaryState) {
        setPrimaryVolumeState(Math.round(primaryState[0] * 100) / 100);
        setPrimaryMutedState(primaryState[1]);
      }

      const defaultDev = list.find((d) => d.isDefault);
      const nonDefaults = list.filter((d) => !d.isDefault);

      setSettings((prev) => {
        const validNonDefaultIds = new Set(nonDefaults.map((d) => d.id));
        let nextMirror =
          prev.mirrorDeviceId && validNonDefaultIds.has(prev.mirrorDeviceId)
            ? prev.mirrorDeviceId
            : "";

        if (!nextMirror && nonDefaults.length > 0) {
          nextMirror = nonDefaults[0].id;
        } else if (!nextMirror && defaultDev && prev.mirrorDeviceId === defaultDev.id) {
          nextMirror = "";
        }

        if (nextMirror === prev.mirrorDeviceId) return prev;
        return { ...prev, mirrorDeviceId: nextMirror };
      });
      setError(null);
    } catch (err) {
      setError(typeof err === "string" ? err : "Impossible de lister les périphériques audio.");
    } finally {
      setIsLoadingDevices(false);
    }
  }, []);

  useEffect(() => {
    let mounted = true;

    const init = async () => {
      await refreshDevices();
      try {
        const status = await invoke<RoutingStatus>("get_routing_status");
        if (!mounted) return;
        setIsRouting(status.isRouting);
      } catch {
        // Ignore initial status query failure.
      }

      if (!initialSyncDone.current) {
        syncMirrorParamsToBackend(settings);
        initialSyncDone.current = true;
      }
    };

    void init();

    const unlistenLevels = listen<AudioLevels>("audio-levels", (event) => {
      if (mounted) {
        setLevels(event.payload);
      }
    });

    const unlistenState = listen<RoutingStatus>("routing-state-changed", (event) => {
      if (mounted) {
        setIsRouting(event.payload.isRouting);
        if (event.payload.mirrorDeviceId) {
          setSettings((prev) =>
            prev.mirrorDeviceId === event.payload.mirrorDeviceId
              ? prev
              : { ...prev, mirrorDeviceId: event.payload.mirrorDeviceId ?? prev.mirrorDeviceId },
          );
        }
        if (!event.payload.isRouting) {
          setLevels(EMPTY_LEVELS);
        }
      }
    });

    const unlistenParams = listen<ChannelParamsSnapshot>("channel-params-changed", (event) => {
      if (mounted) {
        const p = event.payload;
        setPrimaryVolumeState(p.volumeA);
        setPrimaryMutedState(p.muteA);
        setSettings((prev) => ({
          ...prev,
          mirrorVolume: p.volumeB,
          mirrorMuted: p.muteB,
          mirrorDelayMs: p.delayMsB,
        }));
      }
    });

    return () => {
      mounted = false;
      void unlistenLevels.then((fn) => fn());
      void unlistenState.then((fn) => fn());
      void unlistenParams.then((fn) => fn());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const primaryDevice = devices.find((d) => d.isDefault) ?? null;
  const hasSecondDevice = devices.some((d) => !d.isDefault);
  const canStart =
    Boolean(primaryDevice) &&
    Boolean(settings.mirrorDeviceId) &&
    settings.mirrorDeviceId !== primaryDevice?.id;

  const toggleRouting = useCallback(async () => {
    if (isToggling) return;
    setError(null);
    setIsToggling(true);

    try {
      if (isRouting) {
        const status = await invoke<RoutingStatus>("stop_routing");
        setIsRouting(status.isRouting);
        setLevels(EMPTY_LEVELS);
      } else {
        if (!canStart) {
          setError("Connectez un second périphérique de sortie pour activer le miroir.");
          return;
        }
        syncMirrorParamsToBackend(settings);
        const status = await invoke<RoutingStatus>("start_routing", {
          mirrorDeviceId: settings.mirrorDeviceId,
        });
        setIsRouting(status.isRouting);
      }
    } catch (err) {
      setError(typeof err === "string" ? err : "Erreur lors du changement d'état du routage.");
    } finally {
      setIsToggling(false);
    }
  }, [canStart, isRouting, isToggling, settings, syncMirrorParamsToBackend]);

  const setPrimaryDevice = useCallback(
    async (deviceId: string) => {
      if (!deviceId || isSwitchingDevice) return;
      setError(null);
      setIsSwitchingDevice(true);

      const prevPrimaryId = primaryDevice?.id ?? "";
      const isSwapping = deviceId === settings.mirrorDeviceId && Boolean(prevPrimaryId);

      try {
        const status = await invoke<RoutingStatus>("set_primary_device", { deviceId });
        setIsRouting(status.isRouting);

        if (status.mirrorDeviceId) {
          setSettings((prev) => ({ ...prev, mirrorDeviceId: status.mirrorDeviceId ?? "" }));
        } else if (isSwapping) {
          setSettings((prev) => ({ ...prev, mirrorDeviceId: prevPrimaryId }));
        }

        await refreshDevices();
      } catch (err) {
        setError(
          typeof err === "string"
            ? err
            : "Impossible de modifier le périphérique principal Windows.",
        );
      } finally {
        setIsSwitchingDevice(false);
      }
    },
    [isSwitchingDevice, primaryDevice, refreshDevices, settings.mirrorDeviceId],
  );

  const setMirrorDevice = useCallback(
    async (deviceId: string) => {
      if (!deviceId || isSwitchingDevice) return;
      setError(null);

      const previousMirrorId = settings.mirrorDeviceId;
      const isSwappingWithPrimary = Boolean(primaryDevice && deviceId === primaryDevice.id);

      if (isSwappingWithPrimary && !previousMirrorId) {
        setError("La sortie miroir ne peut pas être identique à la sortie Windows par défaut.");
        return;
      }

      if (isSwappingWithPrimary || isRouting) {
        setIsSwitchingDevice(true);
        try {
          const status = await invoke<RoutingStatus>("set_mirror_device", {
            mirrorDeviceId: deviceId,
            previousMirrorId: previousMirrorId || null,
          });
          setIsRouting(status.isRouting);
          setSettings((prev) => ({ ...prev, mirrorDeviceId: deviceId }));

          if (isSwappingWithPrimary) {
            await refreshDevices();
          }
        } catch (err) {
          setError(
            typeof err === "string"
              ? err
              : "Impossible de changer le périphérique miroir.",
          );
        } finally {
          setIsSwitchingDevice(false);
        }
      } else {
        setSettings((prev) => ({ ...prev, mirrorDeviceId: deviceId }));
      }
    },
    [isRouting, isSwitchingDevice, primaryDevice, refreshDevices, settings.mirrorDeviceId],
  );

  const setPrimaryVolume = useCallback((volume: number) => {
    const clamped = Math.min(1.0, Math.max(0, volume));
    setPrimaryVolumeState(clamped);
    void invoke("set_channel_volume", { channel: "A", volume: clamped });
  }, []);

  const setPrimaryMute = useCallback((muted: boolean) => {
    setPrimaryMutedState(muted);
    void invoke("set_channel_mute", { channel: "A", muted });
  }, []);

  const setMirrorVolume = useCallback((volume: number) => {
    const clamped = Math.min(1.5, Math.max(0, volume));
    setSettings((prev) => ({ ...prev, mirrorVolume: clamped }));
    void invoke("set_channel_volume", { channel: "B", volume: clamped });
  }, []);

  const setMirrorMute = useCallback((muted: boolean) => {
    setSettings((prev) => ({ ...prev, mirrorMuted: muted }));
    void invoke("set_channel_mute", { channel: "B", muted });
  }, []);

  const setMirrorDelay = useCallback((delayMs: number) => {
    const clamped = Math.min(300, Math.max(0, Math.round(delayMs)));
    setSettings((prev) => ({ ...prev, mirrorDelayMs: clamped }));
    void invoke("set_channel_delay", { delayMs: clamped });
  }, []);

  const toggleLinkVolumes = useCallback(() => {
    setSettings((prev) => {
      const next = !prev.linkVolumes;
      void invoke("set_link_volumes", { linked: next });
      return { ...prev, linkVolumes: next };
    });
  }, []);

  return {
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
    mirrorDeviceId: settings.mirrorDeviceId,
    mirrorVolume: settings.mirrorVolume,
    mirrorMuted: settings.mirrorMuted,
    mirrorDelayMs: settings.mirrorDelayMs,
    linkVolumes: settings.linkVolumes,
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
  };
}
