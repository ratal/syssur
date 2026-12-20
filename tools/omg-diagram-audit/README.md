# OMG SysML v2 Diagram Audit & Snapshot Harness

Outils et documentation pour comparer de manière reproductible les diagrammes produits par **Syssur** face à :

1. **La spécification normative OMG SysML v2** ([`docs/formal-26-03-02.pdf`](../../docs/formal-26-03-02.pdf), Chapitre `8.2.3` *Graphical Notation* + Tables `1–24` et `26`).
2. **Le corpus officiel `Systems-Modeling/SysML-v2-Release`** (`sysml/src/examples`, 58 workspaces / 96 fichiers `.sysml`).

## Pourquoi PlantUML n'est pas l'oracle visuel normatif

Les fichiers `.puml`/`.svg` générés à partir du corpus OMG sont produits par un parseur Python ad hoc qui traduit tout en diagrammes de classes PlantUML (notation UML approximative, `bind` en pointillé au lieu de `=`, perte de détails sur `send`, rendu dépendant de Java/Graphviz).

C'est pourquoi le harnais sépare deux niveaux complémentaires :

- **Niveau 1 (`omg_semantic_audit.rs`)** — Audit sémantique strict des 58 workspaces : `generate_reference.py --json-manifest` extrait un manifeste JSON (nœuds, stéréotypes, membres, arêtes typées) en ~1 s **sans Java ni PlantUML**, puis Rust compare strictement ce manifeste à la sortie de `syssur-lang` / `syssur-export` et génère `target/omg-diagram-audit/report.{json,md}`.
- **Niveau 2 (`omg_diagram_snapshots.rs`)** — 26 tests normatifs couvrant **l'intégralité du Chapitre `8.2.3` (`8.2.3.1`–`8.2.3.27`) et les 25 tables OMG (Tables `1–24` & `26`)** avec snapshots déterministes (`.scene.json` + `.svg` pur Rust validé par `resvg::usvg`), exécutés à chaque `cargo test --workspace` sans réseau, sans Python et sans Java.

## Utilisation

### 1. Synchroniser les exemples officiels (non-épinglé, sparse-checkout)

```bash
./tools/omg-diagram-audit/sync_examples.sh
# ou vers un autre dossier / branche :
SYSSUR_OMG_EXAMPLES_DIR=/tmp/sysml-v2 SYSSUR_OMG_BRANCH=master ./tools/omg-diagram-audit/sync_examples.sh
```

Le téléchargement est limité à `sysml/src/examples` (~700 Ko).

### 2. Générer le manifeste JSON (sans Java/PlantUML)

```bash
python3 tools/omg-diagram-audit/generate_reference.py \
  --examples-dir examples/omg-sysml-v2-examples/sysml/src/examples \
  --json-manifest target/omg-diagram-audit/manifest.json
```

Options utiles :
- `--write-puml` : écrit aussi les `.puml` sous `--output-dir`
- `--render-svg` : invoque `java -jar <plantuml.jar> -tsvg` (optionnel, pour inspection visuelle humaine côte-à-côte)
- `--workspace ActionTest` : filtre insensible à la casse sur un workspace précis

### 3. Lancer les tests Niveau 2 (26 tests normatifs `8.2.3` / Tables OMG)

```bash
RUSTFLAGS="-D warnings" cargo test -p syssur-export --test omg_diagram_snapshots
```

Pour mettre à jour les snapshots après une modification volontaire et validée visuellement :

```bash
SYSSUR_UPDATE_SNAPSHOTS=1 cargo test -p syssur-export --test omg_diagram_snapshots
```

### 4. Lancer les tests Niveau 1 (audit sémantique strict sur les 58 workspaces)

```bash
cargo test -p syssur-export --test omg_semantic_audit -- --ignored --nocapture
```

Filtre optionnel : `SYSSUR_OMG_FILTER=ActionTest`.  
Le rapport détaillé est systématiquement écrit dans `target/omg-diagram-audit/report.md` et `report.json`.
