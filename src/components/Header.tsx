import { Link2, Link2Off, Play, RefreshCw, Square } from "lucide-react";

interface HeaderProps {
  isRouting: boolean;
  isLoadingDevices: boolean;
  isToggling: boolean;
  canStart: boolean;
  linkVolumes: boolean;
  onToggleRouting: () => void;
  onRefreshDevices: () => void;
  onToggleLinkVolumes: () => void;
}

export function Header({
  isRouting,
  isLoadingDevices,
  isToggling,
  canStart,
  linkVolumes,
  onToggleRouting,
  onRefreshDevices,
  onToggleLinkVolumes,
}: HeaderProps) {
  return (
    <header className="shrink-0 border-b border-[#27272b] bg-[#18181b] px-4 py-2.5 sm:px-6 md:px-8">
      <div className="mx-auto flex w-full max-w-[980px] items-center justify-between gap-2">
        <div className="flex items-center gap-3">
          <div
            aria-hidden="true"
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md border border-[#2f2f35] bg-[#222226]"
          >
            <svg viewBox="0 0 24 24" className="h-4.5 w-4.5" fill="none">
              <rect x="3.5" y="9" width="2.2" height="6" rx="1.1" fill="#22d3ee" />
              <rect x="7.2" y="6" width="2.2" height="12" rx="1.1" fill="#22d3ee" />
              <rect x="10.9" y="4" width="2.2" height="16" rx="1.1" fill="#6ebef5" />
              <rect x="14.6" y="6" width="2.2" height="12" rx="1.1" fill="#a78bfa" />
              <rect x="18.3" y="9" width="2.2" height="6" rx="1.1" fill="#a78bfa" />
            </svg>
          </div>

          <div className="flex items-center gap-2.5">
            <h1 className="text-[15px] font-semibold tracking-tight text-zinc-100">
              DualAudio
            </h1>
            <span className="inline-flex items-center gap-1.5 text-[11px] font-medium text-zinc-400">
              <span
                className={`h-2 w-2 rounded-full ${
                  isRouting ? "bg-[#34c759]" : "border border-[#52525b] bg-transparent"
                }`}
              />
              <span className={isRouting ? "text-zinc-200" : "text-zinc-500"}>
                {isRouting ? "Actif" : "Veille"}
              </span>
            </span>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onToggleLinkVolumes}
            title={
              linkVolumes
                ? "Clavier lié : les touches volume Windows ajustent aussi la sortie miroir"
                : "Clavier indépendant : les touches volume ne pilotent que la sortie Windows"
            }
            className={`inline-flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs font-medium transition cursor-pointer ${
              linkVolumes
                ? "border-[#48484f] bg-[#27272c] text-zinc-100 hover:bg-[#2d2d33]"
                : "border-[#2e2e33] bg-[#202024] text-zinc-400 hover:border-[#3d3d44] hover:text-zinc-200"
            }`}
          >
            {linkVolumes ? (
              <Link2 className="h-3.5 w-3.5 text-zinc-200" />
            ) : (
              <Link2Off className="h-3.5 w-3.5 text-zinc-500" />
            )}
            <span className="hidden sm:inline">Lier clavier</span>
          </button>

          <button
            type="button"
            onClick={onRefreshDevices}
            disabled={isLoadingDevices}
            title="Rafraîchir les périphériques audio"
            className="inline-flex h-8 w-8 items-center justify-center rounded-md border border-[#2e2e33] bg-[#202024] text-zinc-300 transition hover:border-[#3f3f46] hover:bg-[#27272c] hover:text-white disabled:opacity-50 cursor-pointer"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${isLoadingDevices ? "animate-spin" : ""}`} />
          </button>

          <button
            type="button"
            onClick={onToggleRouting}
            disabled={isToggling || (!isRouting && !canStart)}
            title={
              !isRouting && !canStart
                ? "Connectez un second périphérique de sortie distinct"
                : isRouting
                  ? "Arrêter la sortie miroir"
                  : "Activer la sortie miroir"
            }
            className={`inline-flex h-8 items-center gap-1.5 rounded-md px-3.5 text-xs font-semibold transition cursor-pointer disabled:cursor-not-allowed disabled:opacity-40 ${
              isRouting
                ? "border border-[#6e2d31] bg-[#351c1e] text-[#f5979a] hover:bg-[#422225]"
                : "bg-[#ededef] text-[#141416] hover:bg-white"
            }`}
          >
            {isRouting ? (
              <>
                <Square className="h-3 w-3 fill-current" />
                Arrêter
              </>
            ) : (
              <>
                <Play className="h-3 w-3 fill-current" />
                Activer
              </>
            )}
          </button>
        </div>
      </div>
    </header>
  );
}
