# FreeCamSetter

Réglez **n'importe quelle webcam** sous Windows sans le logiciel du fabricant.
Léger (~2,7 Mo), open source, écrit en Rust.

<!-- Ajouter une capture : docs/capture.png -->

## Fonctions

- **Aperçu en direct** plein cadre avec comparaison **avant / après**, grille des tiers, miroir et photo
- **Détection automatique des réglages** : l'appli interroge la caméra et n'affiche que ce qu'elle supporte (luminosité, contraste, exposition, balance des blancs, mise au point, zoom, anti-scintillement…). Les réglages inconnus sont affichés quand même.
- Modes **auto / manuel**, double-clic sur un curseur = valeur d'usine
- **Profils** par caméra (Visio, Contre-jour, Soirée…)
- **Icône près de l'horloge** (~1-2 Mo de RAM, 0 % de processeur au repos) : changement de profil en un clic et réapplication automatique au démarrage de Windows, au branchement de la caméra et quand une appli (Discord, Teams…) l'ouvre
- Accès aux **réglages du pilote** pour les options propres à une marque

## Installation

1. Télécharger `FreeCamSetter.exe` dans les [Releases](../../releases)
2. Le placer dans un dossier fixe, par exemple `%LOCALAPPDATA%\FreeCamSetter\`
3. Le lancer. Si Windows SmartScreen bloque : *Informations complémentaires* → *Exécuter quand même* (l'exécutable n'est pas signé)

Les profils sont enregistrés dans `%APPDATA%\FreeCamSetter\profiles.json`.

| Option | Effet |
|---|---|
| *(aucune)* | Ouvre l'interface |
| `--tray` | Icône près de l'horloge seule |
| `--apply` | Applique les profils une fois puis se ferme |

## Compiler

Prérequis : [Rust](https://rustup.rs) (édition 2024).

```
cargo build --release
```

L'exécutable est dans `target/release/FreeCamSetter.exe`.
Depuis Linux : `rustup target add x86_64-pc-windows-gnu`, MinGW installé, puis `cargo build --release --target x86_64-pc-windows-gnu`.

## Comment ça marche

- **Réglages** : DirectShow (`IAMVideoProcAmp`, `IAMCameraControl`), l'interface standard de Windows pour les webcams UVC. Windows permet de modifier les réglages pendant qu'une autre appli filme.
- **Aperçu** : Media Foundation, dans un thread séparé, avec des tampons d'image réutilisés.
- **Interface** : [egui](https://github.com/emilk/egui), composants dessinés sur mesure.
- **Icône** : Win32 pur, sans interface graphique chargée. Elle est réveillée par Windows (branchement de caméra, usage de la caméra noté dans le registre), sans vérifier en boucle.

## Structure du code

| Fichier | Rôle |
|---|---|
| `src/catalog.rs` | Catalogue des réglages connus (nom, onglet, section, type). **Pour ajouter ou traduire un réglage, ajouter une ligne dans `KNOWN`.** |
| `src/camera.rs` | DirectShow : liste des caméras, découverte des réglages, lecture/écriture, pages du pilote |
| `src/capture.rs` | Aperçu vidéo en direct (Media Foundation) |
| `src/gui.rs` | Interface : aperçu, barres flottantes, panneau à onglets, profils |
| `src/theme.rs` | Couleurs, polices et composants (curseurs, interrupteurs, pastilles) |
| `src/tray.rs` | Icône près de l'horloge (`--tray`) |
| `src/profiles.rs` | Profils (JSON) |
| `src/autostart.rs` | Démarrage avec Windows (`HKCU\...\Run`, sans droits admin) |

## Pistes

- Version Linux (v4l2)
- Annuler / rétablir, raccourcis clavier, loupe de mise au point, zébras d'exposition
- Profil automatique selon l'appli qui utilise la caméra
- Export / import de profils
- Traduction anglaise

Les contributions sont les bienvenues : ouvrez une *issue* ou une *pull request*.

## Licence

Code sous licence [MIT](LICENSE).
Polices [Inter](https://github.com/rsms/inter) et [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) sous licence SIL OFL 1.1 (voir `assets/licences/`).
