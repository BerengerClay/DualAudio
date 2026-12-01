# DualAudio

Application desktop **Windows 11** permettant de dupliquer l'audio système vers **deux périphériques de sortie simultanés** sans pilote virtuel, développée en **Rust** avec **Tauri v2**, **React**, **TypeScript** et **Tailwind CSS**.

![Rust](https://img.shields.io/badge/Rust-2021-orange?logo=rust)
![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?logo=tauri)
![React](https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=black)
![TypeScript](https://img.shields.io/badge/TypeScript-5.8-3178C6?logo=typescript&logoColor=white)
![Windows](https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D6?logo=windows)
![License](https://img.shields.io/badge/License-MIT-green)

<p align="center">
  <img src="docs/screenshot.png" alt="Aperçu de DualAudio" width="680" />
</p>

## Téléchargement

Télécharge simplement le fichier `dualaudio.exe` depuis l'onglet **[Releases](https://github.com/BerengerClay/DualAudio/releases)** de GitHub et lance-le (aucune installation ni pilote virtuel requis sur Windows 10/11).

## Fonctionnalités

- **Sans pilote virtuel :** capture l'audio Windows via **WASAPI Process Loopback** en mode exclusion (`PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE`), éliminant toute boucle de larsen.
- **Sortie Principale native + Sortie Miroir temps réel :**
  - **01 · Principale** utilise directement la sortie par défaut Windows (`0 ms` ajouté, zéro fuite sonore vers les haut-parleurs du PC).
  - **02 · Miroir** diffuse une copie en temps réel via des buffers circulaires *lock-free* (`ringbuf`).
- **Changement et permutation en direct :** change la sortie **Principale** (met directement à jour le périphérique par défaut Windows) ou la sortie **Miroir** à tout moment, même pendant le partage, ou inverse les deux en un clic.
- **Rééchantillonnage automatique :** conversion temps réel via `rubato` lorsque la fréquence de la sortie miroir diffère de `48 kHz` (ex. `44.1 kHz` en Bluetooth).
- **Contrôle indépendant du volume & Mute :** courbe logarithmique cubique (`0–150 %` avec boost sur la sortie miroir) et synchronisation directe avec Windows sur la sortie principale.
- **Synchronisation des touches clavier (`Lier clavier`) :** les touches matérielles `Volume +`, `Volume -` et `Muet` pilotent la sortie principale Windows et ajustent proportionnellement la sortie miroir tout en conservant la balance entre les deux casques.
- **Compensation de latence (`0–300 ms`) :** ligne de retard stéréo lissée sans craquements sur la sortie miroir.
- **VU-mètres stéréo LED 24 segments** en temps réel (~30 Hz) et **réduction dans la zone de notification** (*System Tray*) à la fermeture de la fenêtre sans couper le son.

## Synchronisation et choix de la sortie principale

> [!TIP]
> **Place toujours l'appareil ayant le plus de latence en *Sortie principale (01)* pour obtenir le moins de décalage possible entre les deux sorties.**
>
> - La **Sortie principale (01)** est lue directement par Windows (`0 ms` de latence ajoutée).
> - La **Sortie miroir (02)** passe par DualAudio et dispose du réglage **Délai (`0–300 ms`)** pour la retarder si nécessaire.
>
> **Exemples :**
> - **Casque Bluetooth + Casque filaire (USB / Jack) :** mets le **casque Bluetooth** (le plus lent) en **Sortie principale (01)** et le **casque filaire** en **Sortie miroir (02)**, puis ajuste le **Délai** sur la sortie miroir (souvent entre `150` et `220 ms`) jusqu'à obtenir une synchronisation parfaite.
> - **Deux casques Bluetooth :** mets le casque ayant la plus grande latence en **Sortie principale (01)** et ajuste légèrement le **Délai** sur la **Sortie miroir (02)** si tu entends un décalage.

## Architecture du projet

```text
DualAudio/
├── .github/workflows/
│   └── release.yml                 # Build automatique et publication des Releases
├── docs/
│   └── screenshot.png              # Capture d'écran de l'interface
├── src/                            # Frontend React + TypeScript + Tailwind CSS
│   ├── App.tsx                     # Mise en page principale responsive
│   ├── main.tsx                    # Point d'entrée React
│   ├── index.css                   # Thème graphite sombre et styles faders
│   ├── types/
│   │   └── audio.ts                # Types IPC et paramètres persistés
│   ├── hooks/
│   │   └── useAudioRouter.ts       # État audio, événements Tauri et localStorage
│   └── components/
│       ├── Header.tsx              # Barre d'outils (statut, Lier clavier, Activer)
│       ├── ChannelCard.tsx         # Module console (Principale / Miroir)
│       └── VuMeter.tsx             # VU-mètre stéréo à 24 segments LED
├── src-tauri/                      # Backend Rust & Tauri v2
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   ├── build.rs
│   ├── capabilities/
│   │   └── default.json            # Permissions Tauri v2
│   ├── icons/                      # Icônes application et System Tray
│   └── src/
│       ├── main.rs                 # Point d'entrée Windows
│       ├── lib.rs                  # Configuration Tauri et System Tray
│       ├── audio_engine.rs         # Moteur audio WASAPI, ringbuf, rubato, délai
│       ├── volume_sync.rs          # Observation IAudioEndpointVolumeCallback
│       └── commands.rs             # Commandes IPC exposées au frontend
├── .gitignore
├── index.html
├── LICENSE
├── package.json
├── README.md
├── tsconfig.json
└── vite.config.ts
```

## Prérequis & Compilation

### Prérequis

- **Windows 10 (build 20348+) / Windows 11** (avec [Microsoft Edge WebView2](https://developer.microsoft.com/en-us/microsoft-edge/webview2/), préinstallé sur Windows 11).
- **[Node.js](https://nodejs.org/)** (v20+) et **npm**.
- **Toolchain Rust** (`rustc` et `cargo`) installée via [rustup](https://rustup.rs/) avec les outils de build C++ MSVC.

### Compiler et lancer

```powershell
# Installer les dépendances frontend
npm install

# Lancer en mode développement
npm run tauri dev

# Exécuter les tests unitaires Rust
cargo test --manifest-path src-tauri/Cargo.toml

# Vérification stricte sans avertissements
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings

# Compiler le binaire release autonome
npm run build
cargo build --release --manifest-path src-tauri/Cargo.toml
```

Le binaire compilé est généré dans `src-tauri/target/release/dualaudio.exe`.

## Licence

Ce projet est distribué sous licence [MIT](LICENSE).
