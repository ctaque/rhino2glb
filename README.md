# tds2glb — convertisseur .3ds → .glb en Rust

Portage en Rust de la conversion 3DS → GLB de [xslasd/step2glb](https://github.com/xslasd/step2glb)
(moteur Online3DViewer). Seule dépendance : `serde_json`.

## Utilisation

```sh
cargo build --release
./target/release/tds2glb modele.3ds                 # écrit modele.glb
./target/release/tds2glb modele.3ds sortie.glb --y-up --textures ./textures
```

- `--y-up` : pivote la scène pour que le Z-haut de 3DS devienne le Y-haut de glTF
  (le programme d'origine ne le fait pas : le modèle apparaît couché dans la plupart des visionneuses).
- `--textures <dossier>` : dossier supplémentaire où chercher les textures (le dossier du .3ds est
  toujours parcouru ; la recherche ignore la casse, utile pour les noms 8.3 en majuscules).

## Comme bibliothèque

```rust
let data = std::fs::read("modele.3ds")?;
let res = tds2glb::convert_3ds_to_glb(&data, &tds2glb::Options::default(), |nom| {
    std::fs::read(format!("textures/{nom}")).ok()
})?;
std::fs::write("modele.glb", res.glb)?;
for w in res.warnings { eprintln!("{w}"); }
```

## Ce qui est repris de l'original

Lecture des chunks 3DS (matériaux, couleurs, transparence, texture diffuse et ses transformations,
maillages, UV, groupes de lissage, matrice locale, keyframer : hiérarchie, pivots, position/rotation/échelle
de la première clé), calcul des normales par groupe de lissage, matériau par défaut gris (200,200,200),
un primitive glTF par matériau, couleurs converties sRGB → linéaire, `KHR_texture_transform`.

## Différences volontaires

- La hiérarchie de nœuds est écrite avec des matrices, et chaque maillage est stocké une seule fois
  (les instances 3DS le partagent). L'original recopiait le maillage pour chaque instance et
  construisait des nœuds de façon incorrecte dès qu'il y avait des instances.
- `metallicFactor: 0` sur les matériaux (avec la valeur par défaut glTF de 1, ils apparaissaient sombres/métalliques).
- Seules les textures PNG/JPEG sont intégrées (formats autorisés par glTF) ; les autres (BMP, TGA…) donnent
  un avertissement et le matériau garde sa couleur.
- Fichier tronqué ou corrompu : erreur propre au lieu d'une exception.

## Tests

`cargo test` — les fichiers de `tests/fixtures` viennent du dépôt d'origine. Sur ces fichiers, la géométrie
en coordonnées monde (positions, normales, sens des faces, matériau par triangle) est identique à celle
produite par le moteur JS d'origine, et le validateur Khronos glTF ne signale aucune erreur ni avertissement.
