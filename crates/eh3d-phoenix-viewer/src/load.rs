// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/load.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading a file for the viewer: an EAGLE board (`.brd`) or schematic (`.sch`), or the JSON of
//! the model of a board or of a schematic (`design/board.json`, `design/schematic.json`).

use std::collections::BTreeMap;
use std::path::Path;

use eh3d_phoenix_altium::notice::{not_read_lines, not_read_title};
use eh3d_phoenix_altium::{read_pcbdoc_file, Limits as AltiumLimits};
use eh3d_phoenix_board::Board;
use eh3d_phoenix_eagle_board::{read_board, read_schematic};
use eh3d_phoenix_eaglebin::Report as BinaryReport;
use eh3d_phoenix_model::{DeterministicRandom, IdGenerator, ObjectId, StepClock};
use eh3d_phoenix_project::pcb_branch::read_pcb;
use eh3d_phoenix_rules::Lang;
use eh3d_phoenix_schematic::Schematic;

use crate::codes::{
    ViewError, EAGLE_UNREADABLE, FILE_NOT_RECOGNISED, FILE_UNUSABLE, NOTHING_TO_DRAW,
};
use crate::scene::Scene;
use crate::settings::ViewerSettings;

/// What a file held.
#[derive(Debug, Clone, PartialEq)]
pub enum Document {
    /// A board.
    Board(Box<Board>),
    /// A schematic.
    Schematic(Box<Schematic>),
}

/// A document and how much of its file the reader could not use.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    /// The document.
    pub document: Document,
    /// The parts of an EAGLE file that were not read or were read in a simpler form.
    pub unread: usize,
    /// What those parts are, one line for each warning of the reader.
    pub notes: Vec<String>,
    /// What was not read as it is, for a design that came from a binary file of EAGLE.
    pub binary: Option<Box<BinaryReport>>,
}

/// Ids for the objects read from a file: the same file always gives the same ids.
pub fn id_source() -> Result<impl FnMut() -> ObjectId, ViewError> {
    let mut generator = IdGenerator::new(
        StepClock::new(1_700_000_000_000, 1),
        DeterministicRandom::new(1),
    );
    let mut last = generator
        .generate()
        .map_err(|e| ViewError::new(FILE_UNUSABLE, e.to_string()))?;
    Ok(move || {
        if let Ok(next) = generator.generate() {
            last = next;
        }
        last
    })
}

fn eagle_board(text: &str) -> Result<Loaded, ViewError> {
    let mut new_id = id_source()?;
    let read =
        read_board(text, &mut new_id).map_err(|d| ViewError::new(EAGLE_UNREADABLE, d.message))?;
    Ok(Loaded {
        document: Document::Board(Box::new(read.board)),
        unread: read.diagnostics.len(),
        notes: read.diagnostics.iter().map(|d| d.message.clone()).collect(),
        binary: None,
    })
}

fn eagle_schematic(text: &str) -> Result<Loaded, ViewError> {
    let mut new_id = id_source()?;
    let read = read_schematic(text, &BTreeMap::new(), &mut new_id)
        .map_err(|d| ViewError::new(EAGLE_UNREADABLE, d.message))?;
    Ok(Loaded {
        document: Document::Schematic(Box::new(read.schematic)),
        unread: read.diagnostics.len(),
        notes: read.diagnostics.iter().map(|d| d.message.clone()).collect(),
        binary: None,
    })
}

/// Reads the text of a file. `extension` is the extension of its name, in any case, without the
/// dot; the content decides when it says nothing.
pub fn parse_document(extension: &str, text: &str) -> Result<Loaded, ViewError> {
    match extension.to_ascii_lowercase().as_str() {
        "brd" => return eagle_board(text),
        "sch" => return eagle_schematic(text),
        _ => {}
    }
    if text.trim_start().starts_with('<') {
        return eagle_board(text)
            .or_else(|_| eagle_schematic(text))
            .map_err(|_| {
                ViewError::new(
                    FILE_NOT_RECOGNISED,
                    "an XML file without an EAGLE board or schematic",
                )
            });
    }
    if let Ok(board) = Board::from_bytes(text.as_bytes()) {
        return Ok(Loaded {
            document: Document::Board(Box::new(board)),
            unread: 0,
            notes: Vec::new(),
            binary: None,
        });
    }
    if let Ok(schematic) = Schematic::from_bytes(text.as_bytes()) {
        return Ok(Loaded {
            document: Document::Schematic(Box::new(schematic)),
            unread: 0,
            notes: Vec::new(),
            binary: None,
        });
    }
    Err(ViewError::new(
        FILE_NOT_RECOGNISED,
        "neither the JSON of a board nor the JSON of a schematic",
    ))
}

/// A board of the binary form of EAGLE, with the report of its conversion.
fn binary_board(bytes: &[u8]) -> Result<Loaded, ViewError> {
    let read = eh3d_phoenix_eaglebin::read_binary_board(bytes, &Default::default())
        .map_err(|e| ViewError::new(EAGLE_UNREADABLE, e.to_string()))?;
    let mut loaded = eagle_board(&read.xml)?;
    loaded.unread += read.report.losses();
    loaded.binary = Some(Box::new(read.report));
    Ok(loaded)
}

/// The settings file of the reader of Altium boards, read when it exists.
const ALTIUM_CONFIG: &str = "config/altium.cfg";

/// The limits of the reader of Altium boards: the ones of `config/altium.cfg` when that file
/// exists, the defaults otherwise.
fn altium_limits() -> Result<AltiumLimits, ViewError> {
    let Ok(meta) = std::fs::metadata(ALTIUM_CONFIG) else {
        return Ok(AltiumLimits::default());
    };
    if !meta.is_file() {
        return Ok(AltiumLimits::default());
    }
    if meta.len() > 1024 * 1024 {
        return Err(ViewError::new(
            FILE_UNUSABLE,
            format!("{ALTIUM_CONFIG} is larger than 1 MiB"),
        ));
    }
    let text = std::fs::read_to_string(ALTIUM_CONFIG)
        .map_err(|e| ViewError::new(FILE_UNUSABLE, format!("{ALTIUM_CONFIG}: {e}")))?;
    AltiumLimits::parse(&text).map_err(|e| ViewError::new(FILE_UNUSABLE, e.to_string()))
}

/// A board of Altium Designer (`.PcbDoc`). What the reader left out or changed is counted as
/// `unread`; the window also lists what the reader never reads.
fn altium_board(path: &Path) -> Result<Loaded, ViewError> {
    let limits = altium_limits()?;
    let import = read_pcbdoc_file(path, &limits)
        .map_err(|e| ViewError::new(FILE_UNUSABLE, e.to_string()))?;
    Ok(Loaded {
        unread: import.finding_count(),
        notes: import
            .findings
            .iter()
            .map(|f| format!("{} x{}: {}", f.code, f.count, f.what))
            .collect(),
        document: Document::Board(Box::new(import.board)),
        binary: None,
    })
}

/// The title of the list of what the reader could not read as it is.
pub fn unread_title(lang: Lang) -> &'static str {
    const TITLES: [&str; 8] = [
        "Not read as it is in the file",
        "No leído tal como está en el archivo",
        "Nicht so gelesen, wie es in der Datei steht",
        "Non lu tel quel dans le fichier",
        "Non letto così com'è nel file",
        "ファイルのとおりに読めなかったもの",
        "未按文件原样读取",
        "Não lido tal como está no ficheiro",
    ];
    let column = Lang::ALL
        .iter()
        .position(|l| l.tag() == lang.tag())
        .unwrap_or(0);
    TITLES.get(column).copied().unwrap_or(TITLES[0])
}

/// What is said of a board with copper pours.
pub fn pour_note(lang: Lang) -> &'static str {
    const NOTES: [&str; 8] = [
        "Copper pours are drawn as their borders only: the fill is not worked out here",
        "Las zonas de cobre se dibujan solo con su borde: aquí no se calcula el relleno",
        "Kupferflächen werden nur als Umriss gezeichnet: die Füllung wird hier nicht berechnet",
        "Les plans de cuivre sont dessinés par leur contour : le remplissage n'est pas calculé ici",
        "Le aree di rame sono disegnate solo col bordo: qui il riempimento non è calcolato",
        "銅箔ベタは輪郭だけを描きます。ここでは塗りつぶしを計算しません",
        "覆铜区只画边界：这里不计算填充",
        "As zonas de cobre são desenhadas só pelo contorno: o preenchimento não é calculado aqui",
    ];
    let column = Lang::ALL
        .iter()
        .position(|l| l.tag() == lang.tag())
        .unwrap_or(0);
    NOTES.get(column).copied().unwrap_or(NOTES[0])
}

/// True for a project whose branch `pcb/` holds a board and a schematic: only the board is
/// opened, and the window says so.
pub fn schematic_left_closed(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("eh3d"))
        && read_pcb(path).is_ok_and(|parts| parts.board.is_some() && parts.schematic.is_some())
}

/// What is said of a project that holds a schematic beside the board that was opened.
pub fn second_design_note(lang: Lang) -> &'static str {
    const NOTES: [&str; 8] = [
        "This project also holds a schematic: only the board is open here",
        "Este proyecto contiene además un esquema: aquí solo está abierta la placa",
        "Dieses Projekt enthält auch einen Schaltplan: hier ist nur die Platine geöffnet",
        "Ce projet contient aussi un schéma : seule la carte est ouverte ici",
        "Questo progetto contiene anche uno schema: qui è aperta solo la scheda",
        "このプロジェクトには回路図も含まれています。ここで開いているのは基板だけです",
        "该工程还包含原理图：这里只打开了电路板",
        "Este projeto contém também um esquema: aqui só está aberta a placa",
    ];
    let column = Lang::ALL
        .iter()
        .position(|l| l.tag() == lang.tag())
        .unwrap_or(0);
    NOTES.get(column).copied().unwrap_or(NOTES[0])
}

/// What the reader of Altium boards never reads, as a title and a list in the language `lang`,
/// when the file of the document is an Altium board (`.PcbDoc`); nothing for any other file.
pub fn altium_notice(
    input: Option<&Path>,
    lang: Lang,
) -> Option<(&'static str, Vec<&'static str>)> {
    let is_altium = input
        .and_then(Path::extension)
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pcbdoc"));
    if !is_altium {
        return None;
    }
    let column = Lang::ALL
        .iter()
        .position(|l| l.tag() == lang.tag())
        .unwrap_or(0);
    Some((not_read_title(column), not_read_lines(column)))
}

/// Reads a file, refusing one larger than the settings allow.
pub fn read_document(path: &Path, settings: &ViewerSettings) -> Result<Loaded, ViewError> {
    let size = std::fs::metadata(path)
        .map_err(|e| ViewError::new(FILE_UNUSABLE, e.to_string()))?
        .len();
    if size > settings.max_file_bytes {
        return Err(ViewError::new(
            FILE_UNUSABLE,
            format!(
                "the file is {size} bytes, the limit is {}",
                settings.max_file_bytes
            ),
        ));
    }
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if extension.eq_ignore_ascii_case("eh3d") {
        return project_document(path);
    }
    if extension.eq_ignore_ascii_case("pcbdoc") {
        return altium_board(path);
    }
    let bytes = std::fs::read(path).map_err(|e| ViewError::new(FILE_UNUSABLE, e.to_string()))?;
    if eh3d_phoenix_eaglebin::looks_binary(&bytes) {
        return binary_board(&bytes);
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| ViewError::new(FILE_NOT_RECOGNISED, "the file is not UTF-8 text"))?;
    parse_document(extension, &text)
}

/// The board, or else the schematic, of the branch `pcb/` of an `.eh3d` project, with the count
/// of what was not read when the design was imported.
fn project_document(path: &Path) -> Result<Loaded, ViewError> {
    let parts = read_pcb(path).map_err(|e| ViewError::new(FILE_UNUSABLE, e.to_string()))?;
    let unread = parts
        .origin
        .as_ref()
        .map_or(0, |o| usize::try_from(o.not_read).unwrap_or(usize::MAX));
    let Some(bytes) = parts.board.or(parts.schematic) else {
        return Err(ViewError::new(
            NOTHING_TO_DRAW,
            "the branch pcb/ holds neither a board nor a schematic",
        ));
    };
    let text = String::from_utf8(bytes)
        .map_err(|_| ViewError::new(FILE_NOT_RECOGNISED, "the design is not UTF-8 text"))?;
    let mut loaded = parse_document("json", &text)?;
    loaded.unread = unread;
    Ok(loaded)
}

/// Draws a document, and refuses one that has nothing to draw.
pub fn scene_of(document: &Document, settings: &ViewerSettings) -> Result<Scene, ViewError> {
    let scene = match document {
        Document::Board(board) => Scene::from_board(board, settings)?,
        Document::Schematic(schematic) => Scene::from_schematic(schematic, settings)?,
    };
    if scene.prims.is_empty() {
        return Err(ViewError::new(NOTHING_TO_DRAW, ""));
    }
    Ok(scene)
}

/// Reads and draws a file.
pub fn open(path: &Path, settings: &ViewerSettings) -> Result<(Scene, usize), ViewError> {
    let loaded = read_document(path, settings)?;
    let scene = scene_of(&loaded.document, settings)?;
    Ok((scene, loaded.unread))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;
    use crate::scene::SceneKind;
    use eh3d_phoenix_eagle_board::{write_board, write_schematic};

    fn temp_file(name: &str, content: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, content).unwrap();
        (dir, path)
    }

    #[test]
    fn a_project_with_a_board_and_a_schematic_says_that_one_is_not_open() {
        use eh3d_phoenix_project::pcb_branch::{write_pcb, NewPcbProject, PcbParts};

        let dir = tempfile::tempdir().unwrap();
        let alone = dir.path().join("alone.eh3d");
        let mut parts = PcbParts {
            board: Some(sample::board().to_bytes().unwrap()),
            ..PcbParts::default()
        };
        write_pcb(&alone, None, &parts, &NewPcbProject::default(), "0.0.0").unwrap();
        assert!(!schematic_left_closed(&alone));
        let both = dir.path().join("both.eh3d");
        parts.schematic = Some(sample::schematic().to_bytes().unwrap());
        write_pcb(&both, None, &parts, &NewPcbProject::default(), "0.0.0").unwrap();
        assert!(schematic_left_closed(&both));
        let loaded = read_document(&both, &ViewerSettings::default()).unwrap();
        assert!(matches!(loaded.document, Document::Board(_)));
        assert!(!schematic_left_closed(&dir.path().join("missing.eh3d")));
    }

    #[test]
    fn what_the_reader_could_not_read_is_kept_line_by_line() {
        let text = write_board(&sample::board()).text;
        let holed = text.replacen("<plain>", "<plain><hole x=\"1\" y=\"1\" drill=\"0\"/>", 1);
        assert_ne!(holed, text);
        let loaded = parse_document("brd", &holed).unwrap();
        assert!(
            loaded.notes.iter().any(|n| n.contains("1 hole element(s)")),
            "{:?}",
            loaded.notes
        );
        assert_eq!(loaded.notes.len(), loaded.unread);
    }

    #[test]
    fn the_json_of_a_board_and_of_a_schematic_are_told_apart() {
        let board = sample::board();
        let bytes = board.to_bytes().unwrap();
        let loaded = parse_document("json", std::str::from_utf8(&bytes).unwrap()).unwrap();
        assert_eq!(loaded.document, Document::Board(Box::new(board)));
        let schematic = sample::schematic();
        let bytes = schematic.to_bytes().unwrap();
        let loaded = parse_document("JSON", std::str::from_utf8(&bytes).unwrap()).unwrap();
        assert_eq!(loaded.document, Document::Schematic(Box::new(schematic)));
    }

    #[test]
    fn something_else_is_refused_with_its_code() {
        for (ext, text) in [
            ("json", "{\"hello\": 1}"),
            ("txt", "plain words"),
            ("json", ""),
            ("xml", "<html></html>"),
        ] {
            let error = parse_document(ext, text).unwrap_err();
            assert_eq!(error.code, FILE_NOT_RECOGNISED, "{ext} {text}");
        }
        let error = parse_document("brd", "<html></html>").unwrap_err();
        assert_eq!(error.code, EAGLE_UNREADABLE);
        let error = parse_document("sch", "not xml at all").unwrap_err();
        assert_eq!(error.code, EAGLE_UNREADABLE);
    }

    #[test]
    fn an_eagle_board_written_by_this_code_is_read_and_drawn() {
        let board = sample::board();
        let written = write_board(&board);
        let loaded = parse_document("brd", &written.text).unwrap();
        let Document::Board(read) = &loaded.document else {
            panic!("not a board");
        };
        assert_eq!(read.tracks.len(), board.tracks.len());
        let scene = scene_of(&loaded.document, &ViewerSettings::default()).unwrap();
        assert_eq!(scene.kind, SceneKind::Board);
        assert!(!scene.prims.is_empty());
        // the content decides when the extension says nothing
        let again = parse_document("", &written.text).unwrap();
        assert!(matches!(again.document, Document::Board(_)));
    }

    #[test]
    fn an_eagle_schematic_written_by_this_code_is_read_and_drawn() {
        let board = sample::board();
        let schematic = sample::schematic();
        let written = write_schematic(&board, &schematic);
        let loaded = parse_document("sch", &written.text).unwrap();
        assert!(matches!(loaded.document, Document::Schematic(_)));
        let again = parse_document("xml", &written.text).unwrap();
        assert!(matches!(again.document, Document::Schematic(_)));
        let scene = scene_of(&loaded.document, &ViewerSettings::default()).unwrap();
        assert_eq!(scene.kind, SceneKind::Schematic);
    }

    #[test]
    fn a_file_is_read_from_its_path_and_a_missing_or_large_one_is_refused() {
        let board = sample::board();
        let (_dir, path) = temp_file("board.json", &board.to_bytes().unwrap());
        let (scene, unread) = open(&path, &ViewerSettings::default()).unwrap();
        assert_eq!(unread, 0);
        assert_eq!(scene.prims.len(), 15);
        let missing = path.with_file_name("nothing.json");
        assert_eq!(
            open(&missing, &ViewerSettings::default()).unwrap_err().code,
            FILE_UNUSABLE
        );
        let tiny = ViewerSettings::parse("max_file_bytes = 10").unwrap();
        assert_eq!(open(&path, &tiny).unwrap_err().code, FILE_UNUSABLE);
        let (_dir2, binary) = temp_file("binary.json", &[0xff, 0xfe, 0x00, 0x80]);
        assert_eq!(
            open(&binary, &ViewerSettings::default()).unwrap_err().code,
            FILE_NOT_RECOGNISED
        );
    }

    #[test]
    fn a_document_with_nothing_to_draw_is_refused() {
        let empty = Document::Board(Box::default());
        let error = scene_of(&empty, &ViewerSettings::default()).unwrap_err();
        assert_eq!(error.code, NOTHING_TO_DRAW);
        let empty = Document::Schematic(Box::default());
        assert_eq!(
            scene_of(&empty, &ViewerSettings::default())
                .unwrap_err()
                .code,
            NOTHING_TO_DRAW
        );
    }

    #[test]
    fn the_ids_of_a_file_are_the_same_every_time() {
        let mut first = id_source().unwrap();
        let mut second = id_source().unwrap();
        for _ in 0..5 {
            assert_eq!(first(), second());
        }
        assert_ne!(first(), first());
    }
}
