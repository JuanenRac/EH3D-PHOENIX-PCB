// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-cli/src/commands.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The table of the commands of `phoenix`: the one list that the dispatch of `run`, the listing of
//! `phoenix --help` and `phoenix help` all read. Each row has the name, the topic of the help, the
//! document that describes it, a summary in the eight languages (en, es, de, fr, it, ja, zh, pt, the
//! order of `Language::ALL`) and the function that carries it out.

use std::io::Write;

/// The function that carries out a command: the arguments after its name, the output and the error
/// stream. It returns the exit code.
pub type Handler = fn(&[&str], &mut dyn Write, &mut dyn Write) -> i32;

/// The topics of `phoenix help`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    /// The topic `schematic`.
    Schematic,
    /// The topic `board`.
    Board,
    /// The topic `libraries`.
    Libraries,
    /// The topic `manufacturing`.
    Manufacturing,
    /// The topic `simulation`.
    Simulation,
    /// The topic `rf`.
    Rf,
    /// The topic `signal`.
    Signal,
    /// The topic `formats`.
    Formats,
    /// The topic `safety`.
    Safety,
    /// The topic `errors`.
    Errors,
    /// The topic `scripts`.
    Scripts,
}

/// One command of the table.
pub struct Command {
    /// The word that follows `phoenix`.
    pub name: &'static str,
    /// The topic of the help that lists it.
    pub topic: Topic,
    /// The document that describes it, from the root of the repository.
    pub doc: &'static str,
    /// A one-line summary in en, es, de, fr, it, ja, zh and pt.
    pub summary: [&'static str; 8],
    /// The function that carries it out, or none for the words that `run` handles itself.
    pub run: Option<Handler>,
}

/// The summary of the command `help`, which is not in the table because `run` answers it.
pub const HELP_SUMMARY: [&str; 8] = [
    "help on a topic or on a command, in the language of --lang",
    "ayuda de un tema o de un comando, en el idioma de --lang",
    "Hilfe zu einem Thema oder Befehl in der Sprache von --lang",
    "aide sur un thème ou une commande, dans la langue de --lang",
    "guida su un tema o un comando, nella lingua di --lang",
    "トピックまたはコマンドのヘルプ（--lang の言語）",
    "关于某个主题或命令的帮助，语言由 --lang 决定",
    "ajuda sobre um tema ou um comando, no idioma de --lang",
];

/// Every command, in the order of `phoenix --help`.
pub static COMMANDS: &[Command] = &[
    Command {
        name: "inventory",
        topic: Topic::Formats,
        doc: "docs/CORPUS.md",
        summary: ["count the design files of a private folder without showing any name or value", "cuenta los ficheros de diseño de una carpeta privada sin mostrar nombres ni valores", "zählt die Entwurfsdateien eines privaten Ordners, ohne Namen oder Werte zu zeigen", "compte les fichiers de conception d'un dossier privé sans montrer ni nom ni valeur", "conta i file di progetto di una cartella privata senza mostrare nomi o valori", "非公開フォルダの設計ファイルを、名前や値を表示せずに数える", "统计私有文件夹中的设计文件，不显示任何名称或数值", "conta os ficheiros de projeto de uma pasta privada sem mostrar nomes nem valores"],
        run: None,
    },
    Command {
        name: "eagle-rate",
        topic: Topic::Formats,
        doc: "docs/CORPUS.md",
        summary: ["copy a folder of EAGLE files and measure how many the reader reads", "copia una carpeta de ficheros EAGLE y mide cuántos lee el lector", "kopiert einen Ordner mit EAGLE-Dateien und misst, wie viele der Leser liest", "copie un dossier de fichiers EAGLE et mesure combien le lecteur en lit", "copia una cartella di file EAGLE e misura quanti ne legge il lettore", "EAGLE ファイルのフォルダをコピーし、リーダが読める数を測る", "复制一个 EAGLE 文件夹并统计读取器能读取多少个", "copia uma pasta de ficheiros EAGLE e mede quantos o leitor lê"],
        run: None,
    },
    Command {
        name: "stackup",
        topic: Topic::Signal,
        doc: "docs/STACKUP.md",
        summary: ["impedance, delay and losses of the lines of a stack-up", "impedancia, retardo y pérdidas de las líneas de un apilado", "Impedanz, Laufzeit und Verluste der Leitungen eines Lagenaufbaus", "impédance, retard et pertes des lignes d'un empilage", "impedenza, ritardo e perdite delle linee di uno stack-up", "層構成の線路のインピーダンス・遅延・損失", "叠层中传输线的阻抗、延迟和损耗", "impedância, atraso e perdas das linhas de um empilhamento"],
        run: Some(crate::stackup_command),
    },
    Command {
        name: "spread",
        topic: Topic::Signal,
        doc: "docs/STACKUP.md",
        summary: ["lowest and highest impedance of a line when its width, height and permittivity are off by their tolerances", "impedancia más baja y más alta de una línea cuando su ancho, altura y permitividad se desvían por sus tolerancias", "niedrigste und höchste Impedanz einer Leitung, wenn Breite, Höhe und Permittivität um ihre Toleranzen abweichen", "impédance la plus basse et la plus haute d'une ligne quand sa largeur, sa hauteur et sa permittivité s'écartent de leurs tolérances", "impedenza più bassa e più alta di una linea quando larghezza, altezza e permittività si scostano per le loro tolleranze", "幅・高さ・誘電率が許容差だけずれたときの線路の最低・最高インピーダンス", "线宽、介质高度和介电常数各偏离其公差时线路的最低和最高阻抗", "impedância mais baixa e mais alta de uma linha quando a largura, a altura e a permitividade se desviam pelas suas tolerâncias"],
        run: Some(crate::spread::spread_command),
    },
    Command {
        name: "materials",
        topic: Topic::Libraries,
        doc: "docs/STACKUP.md",
        summary: ["browse the board materials database (Dk, Df, glass transition)", "consulta la base de materiales de placa (Dk, Df, transición vítrea)", "durchsucht die Leiterplatten-Materialdatenbank (Dk, Df, Glasübergang)", "consulte la base des matériaux de carte (Dk, Df, transition vitreuse)", "consulta la base dei materiali delle schede (Dk, Df, transizione vetrosa)", "基板材料データベース（Dk、Df、ガラス転移）を参照する", "查询板材数据库（Dk、Df、玻璃化转变）", "consulta a base de materiais de placa (Dk, Df, transição vítrea)"],
        run: Some(crate::materials::materials_command),
    },
    Command {
        name: "check",
        topic: Topic::Board,
        doc: "docs/RULES.md",
        summary: ["design rules of a board: widths, clearances, drills, rings, edges, silkscreen", "reglas de diseño de una placa: anchos, separaciones, taladros, anillos, bordes, serigrafía", "Entwurfsregeln einer Platine: Breiten, Abstände, Bohrungen, Ringe, Ränder, Bestückungsdruck", "règles de conception d'une carte : largeurs, dégagements, perçages, anneaux, bords, sérigraphie", "regole di progetto di una scheda: larghezze, distanze, fori, anelli, bordi, serigrafia", "基板の設計ルール：幅、間隔、穴、リング、端、シルク", "电路板的设计规则：线宽、间距、钻孔、焊环、板边、丝印", "regras de projeto de uma placa: larguras, afastamentos, furos, anéis, bordos, serigrafia"],
        run: Some(crate::check::check),
    },
    Command {
        name: "connectivity",
        topic: Topic::Board,
        doc: "docs/RULES.md",
        summary: ["shorts and unrouted nets, and the board against the schematic", "cortocircuitos y redes sin rutar, y la placa frente al esquema", "Kurzschlüsse und nicht verlegte Netze sowie die Platine gegen den Schaltplan", "courts-circuits et réseaux non routés, et la carte face au schéma", "cortocircuiti e reti non instradate, e la scheda rispetto allo schema", "ショートと未配線のネット、および基板と回路図の突き合わせ", "短路和未布线的网络，以及电路板与原理图的比对", "curto-circuitos e redes por ligar, e a placa face ao esquema"],
        run: Some(crate::check::connectivity),
    },
    Command {
        name: "erc",
        topic: Topic::Schematic,
        doc: "docs/ERC.md",
        summary: ["electrical rule check of a schematic", "comprobación de reglas eléctricas de un esquema", "elektrische Regelprüfung eines Schaltplans", "vérification des règles électriques d'un schéma", "controllo delle regole elettriche di uno schema", "回路図の電気ルールチェック", "原理图的电气规则检查", "verificação das regras elétricas de um esquema"],
        run: Some(crate::design::erc),
    },
    Command {
        name: "sync",
        topic: Topic::Schematic,
        doc: "docs/SCHEMATIC_EDIT.md",
        summary: ["transfer the schematic to the board and back, as a package that can be undone", "pasa el esquema a la placa y viceversa, como un paquete reversible", "überträgt den Schaltplan auf die Platine und zurück, als umkehrbares Paket", "transfère le schéma vers la carte et inversement, en paquet réversible", "trasferisce lo schema alla scheda e viceversa, come pacchetto reversibile", "回路図から基板へ、またその逆へ、元に戻せるパッケージとして反映する", "把原理图同步到电路板，或反向同步，作为可撤销的整体", "passa o esquema para a placa e vice-versa, como um pacote reversível"],
        run: Some(crate::design::sync),
    },
    Command {
        name: "annotate",
        topic: Topic::Schematic,
        doc: "docs/ANNOTATE.md",
        summary: ["annotation back into the schematic as a plan read before it is applied", "anotación de vuelta al esquema como un plan que se lee antes de aplicarlo", "Rückannotation in den Schaltplan als Plan, der vor dem Anwenden gelesen wird", "annotation retour dans le schéma, en plan lu avant d'être appliqué", "annotazione di ritorno nello schema come piano da leggere prima di applicarlo", "回路図への逆アノテーションを、適用前に確認する計画として出す", "把反向标注作为先审阅后应用的计划写回原理图", "anotação de volta ao esquema como um plano lido antes de ser aplicado"],
        run: Some(crate::annotate::annotate),
    },
    Command {
        name: "export",
        topic: Topic::Manufacturing,
        doc: "docs/EXPORT.md",
        summary: ["Gerber X2, drill, placement and bill of materials files with a checksum manifest", "ficheros Gerber X2, de taladros, de posición y lista de materiales con manifiesto de sumas", "Gerber-X2-, Bohr-, Bestückungs- und Stücklistendateien mit Prüfsummen-Manifest", "fichiers Gerber X2, de perçage, de placement et nomenclature avec manifeste de sommes", "file Gerber X2, di foratura, di posizione e distinta base con manifesto di checksum", "Gerber X2、ドリル、実装位置、部品表のファイルとチェックサム一覧を作る", "生成 Gerber X2、钻孔、贴装坐标和物料清单文件及校验清单", "ficheiros Gerber X2, de furação, de posição e lista de materiais com manifesto de somas"],
        run: Some(crate::export::export),
    },
    Command {
        name: "rf",
        topic: Topic::Rf,
        doc: "docs/RF.md",
        summary: ["Touchstone files, impedance matching and ladder filters", "ficheros Touchstone, adaptación de impedancias y filtros en escalera", "Touchstone-Dateien, Impedanzanpassung und Abzweigfilter", "fichiers Touchstone, adaptation d'impédance et filtres en échelle", "file Touchstone, adattamento d'impedenza e filtri a scala", "Touchstone ファイル、インピーダンス整合、ラダーフィルタ", "Touchstone 文件、阻抗匹配和梯形滤波器", "ficheiros Touchstone, adaptação de impedâncias e filtros em escada"],
        run: Some(crate::rf::rf),
    },
    Command {
        name: "rfgen",
        topic: Topic::Rf,
        doc: "docs/RFGEN.md",
        summary: ["draw microstrip RF structures from the stack-up and the frequency", "dibuja estructuras RF de microstrip a partir del apilado y la frecuencia", "zeichnet Mikrostreifen-HF-Strukturen aus Lagenaufbau und Frequenz", "dessine des structures RF microruban à partir de l'empilage et de la fréquence", "disegna strutture RF microstrip dallo stack-up e dalla frequenza", "層構成と周波数からマイクロストリップ RF 構造を描く", "根据叠层和频率绘制微带射频结构", "desenha estruturas RF em microstrip a partir do empilhamento e da frequência"],
        run: Some(crate::rfgen::rfgen_command),
    },
    Command {
        name: "kicad-read",
        topic: Topic::Formats,
        doc: "docs/KICAD.md",
        summary: ["read a KiCad 6 to 9 file and summarise what was kept and left out", "lee un fichero de KiCad 6 a 9 y resume lo que se conservó y lo que no", "liest eine KiCad-6-bis-9-Datei und fasst zusammen, was erhalten blieb und was nicht", "lit un fichier KiCad 6 à 9 et résume ce qui a été gardé ou laissé de côté", "legge un file KiCad da 6 a 9 e riassume ciò che è rimasto e ciò che no", "KiCad 6〜9 のファイルを読み、保持した内容と除外した内容を要約する", "读取 KiCad 6 至 9 文件，并汇总保留和舍弃的内容", "lê um ficheiro KiCad 6 a 9 e resume o que ficou e o que ficou de fora"],
        run: Some(crate::kicad::kicad_read),
    },
    Command {
        name: "kicad-import",
        topic: Topic::Formats,
        doc: "docs/KICAD_IMPORT.md",
        summary: ["read a whole KiCad project into the design model with one report", "lee un proyecto de KiCad completo en el modelo de diseño con un informe", "liest ein ganzes KiCad-Projekt mit einem Bericht in das Entwurfsmodell", "lit un projet KiCad entier dans le modèle de conception avec un rapport", "legge un intero progetto KiCad nel modello di progetto con un rapporto", "KiCad プロジェクト全体を 1 つのレポート付きで設計モデルに読み込む", "把整个 KiCad 工程读入设计模型并给出一份报告", "lê um projeto KiCad completo para o modelo de projeto com um relatório"],
        run: Some(crate::kicad_import::kicad_import),
    },
    Command {
        name: "kicad-export",
        topic: Topic::Formats,
        doc: "docs/KICAD_EXPORT.md",
        summary: ["write a board, a schematic or a library as KiCad 8 files", "escribe una placa, un esquema o una biblioteca como ficheros de KiCad 8", "schreibt eine Platine, einen Schaltplan oder eine Bibliothek als KiCad-8-Dateien", "écrit une carte, un schéma ou une bibliothèque en fichiers KiCad 8", "scrive una scheda, uno schema o una libreria come file KiCad 8", "基板・回路図・ライブラリを KiCad 8 のファイルとして書き出す", "把电路板、原理图或库写成 KiCad 8 文件", "escreve uma placa, um esquema ou uma biblioteca como ficheiros KiCad 8"],
        run: Some(crate::kicad_export::kicad_export),
    },
    Command {
        name: "kicad-legacy-import",
        topic: Topic::Formats,
        doc: "docs/KICAD.md",
        summary: ["report what a file of the older text formats of KiCad holds (.sch, .net, .cmp, .pro, .brd)", "informa de lo que contiene un fichero de los formatos de texto antiguos de KiCad (.sch, .net, .cmp, .pro, .brd)", "meldet, was eine Datei der älteren KiCad-Textformate enthält (.sch, .net, .cmp, .pro, .brd)", "indique ce que contient un fichier des anciens formats texte de KiCad (.sch, .net, .cmp, .pro, .brd)", "riferisce che cosa contiene un file dei vecchi formati di testo di KiCad (.sch, .net, .cmp, .pro, .brd)", "KiCad の旧テキスト形式のファイル (.sch, .net, .cmp, .pro, .brd) の内容を報告する", "报告 KiCad 旧版文本格式文件 (.sch, .net, .cmp, .pro, .brd) 的内容", "indica o que contém um ficheiro dos formatos de texto antigos do KiCad (.sch, .net, .cmp, .pro, .brd)"],
        run: Some(crate::kicad_legacy_import::kicad_legacy_import_command),
    },
    Command {
        name: "kicad-relink",
        topic: Topic::Libraries,
        doc: "docs/KICAD.md",
        summary: ["replace the footprints of a KiCad board with those of a library, keeping place and nets", "sustituye las huellas de una placa de KiCad por las de una biblioteca, conservando posición y redes", "ersetzt die Footprints einer KiCad-Platine durch die einer Bibliothek; Lage und Netze bleiben", "remplace les empreintes d'une carte KiCad par celles d'une bibliothèque, en gardant places et nets", "sostituisce le impronte di una scheda KiCad con quelle di una libreria, mantenendo posizioni e reti", "位置とネットを保ったまま KiCad 基板のフットプリントをライブラリのものに置き換える", "用库中的封装替换 KiCad 电路板上的封装，保留位置和网络", "substitui as pegadas de uma placa KiCad pelas de uma biblioteca, mantendo posições e redes"],
        run: Some(crate::kicad_relink::kicad_relink),
    },
    Command {
        name: "kicad-rules",
        topic: Topic::Formats,
        doc: "docs/KICAD.md",
        summary: ["turn the settings and custom rules of a KiCad project into a rule file", "convierte los ajustes y las reglas propias de un proyecto de KiCad en un fichero de reglas", "wandelt Einstellungen und eigene Regeln eines KiCad-Projekts in eine Regeldatei um", "convertit les réglages et les règles propres d'un projet KiCad en fichier de règles", "converte le impostazioni e le regole personalizzate di un progetto KiCad in un file di regole", "KiCad プロジェクトの設定とカスタムルールをルールファイルに変換する", "把 KiCad 工程的设置和自定义规则转换为规则文件", "converte as definições e as regras próprias de um projeto KiCad num ficheiro de regras"],
        run: Some(crate::kicad_dru_rules::kicad_rules_command),
    },
    Command {
        name: "sanitize",
        topic: Topic::Libraries,
        doc: "docs/SANITIZER.md",
        summary: ["find duplicated footprints, symbols and devices in a folder of EAGLE libraries", "encuentra huellas, símbolos y dispositivos duplicados en una carpeta de bibliotecas EAGLE", "findet doppelte Footprints, Symbole und Bauteile in einem Ordner mit EAGLE-Bibliotheken", "trouve les empreintes, symboles et composants en double dans un dossier de bibliothèques EAGLE", "trova impronte, simboli e dispositivi duplicati in una cartella di librerie EAGLE", "EAGLE ライブラリのフォルダで重複したフットプリント・シンボル・デバイスを探す", "在 EAGLE 库文件夹中查找重复的封装、符号和器件", "encontra footprints, símbolos e dispositivos duplicados numa pasta de bibliotecas EAGLE"],
        run: Some(crate::sanitize::sanitize_command),
    },
    Command {
        name: "script",
        topic: Topic::Scripts,
        doc: "docs/SCRIPT.md",
        summary: ["run, check and list scripts on a board, a schematic or a library", "ejecuta, comprueba y lista scripts sobre una placa, un esquema o una biblioteca", "führt Skripte auf Platine, Schaltplan oder Bibliothek aus, prüft und listet sie", "exécute, vérifie et liste des scripts sur une carte, un schéma ou une bibliothèque", "esegue, controlla ed elenca script su una scheda, uno schema o una libreria", "基板・回路図・ライブラリに対するスクリプトの実行・検査・一覧", "对电路板、原理图或库运行、检查和列出脚本", "executa, verifica e lista scripts sobre uma placa, um esquema ou uma biblioteca"],
        run: Some(crate::script::script_command),
    },
    Command {
        name: "cam-import",
        topic: Topic::Formats,
        doc: "docs/SCRIPT.md",
        summary: ["read an output job (.cam) into an export profile", "lee un trabajo de salida (.cam) como perfil de exportación", "liest einen Ausgabejob (.cam) in ein Exportprofil", "lit un travail de sortie (.cam) dans un profil d'export", "legge un job di uscita (.cam) in un profilo di esportazione", "出力ジョブ（.cam）をエクスポートプロファイルに読み込む", "把输出作业（.cam）读成导出配置", "lê um trabalho de saída (.cam) para um perfil de exportação"],
        run: Some(crate::script::cam_import_command),
    },
    Command {
        name: "ulp",
        topic: Topic::Scripts,
        doc: "docs/ULP.md",
        summary: ["read the user programs of the reference tool, report what they use and what is covered, and run one with limits (computation and read-only walks)", "lee los programas de usuario de la herramienta de referencia, informa de lo que usan y de lo que está cubierto, y ejecuta uno con límites (cálculo y recorridos de solo lectura)", "liest die Benutzerprogramme des Referenzwerkzeugs, berichtet, was sie verwenden und was abgedeckt ist, und führt eines mit Grenzen aus (Berechnung und schreibgeschützte Durchläufe)", "lit les programmes utilisateur de l'outil de référence, indique ce qu'ils utilisent et ce qui est couvert, et en exécute un avec des limites (calcul et parcours en lecture seule)", "legge i programmi utente dello strumento di riferimento, riferisce cosa usano e cosa è coperto, ed esegue un programma con limiti (calcolo e scansioni di sola lettura)", "参照ツールのユーザープログラムを読み、使用内容と対応状況を報告し、制限付きで1つを実行する（計算と読み取り専用の走査）", "读取参照工具的用户程序，报告它们使用的内容和覆盖情况，并在限制下运行其中一个（计算和只读遍历）", "lê os programas de utilizador da ferramenta de referência, indica o que usam e o que está coberto, e executa um com limites (cálculo e percursos só de leitura)"],
        run: Some(crate::ulp::ulp_command),
    },
    Command {
        name: "ai",
        topic: Topic::Scripts,
        doc: "docs/AI.md",
        summary: ["the bounded assistance, off by default: shows what would be sent, sends only what you confirm one operation at a time, and gives back a proposal to review that is never applied", "la asistencia acotada, apagada de serie: muestra lo que se enviaría, envía solo lo que usted confirma operación a operación y devuelve una propuesta para revisar que nunca se aplica", "die begrenzte Assistenz, standardmäßig aus: zeigt, was gesendet würde, sendet nur, was Sie Vorgang für Vorgang bestätigen, und liefert einen Vorschlag zur Prüfung, der nie angewendet wird", "l'assistance bornée, désactivée par défaut : montre ce qui serait envoyé, n'envoie que ce que vous confirmez opération par opération et rend une proposition à examiner qui n'est jamais appliquée", "l'assistenza circoscritta, spenta di serie: mostra cosa verrebbe inviato, invia solo ciò che confermi operazione per operazione e restituisce una proposta da rivedere che non viene mai applicata", "既定でオフの限定アシスタンス：送信される内容を表示し、操作ごとに確認したものだけを送り、決して適用されない確認用の提案を返す", "默认关闭的受限辅助功能：显示将要发送的内容，只发送您逐次确认的内容，并返回一份永不自动应用、供审阅的建议", "a assistência limitada, desligada por omissão: mostra o que seria enviado, envia só o que confirmar operação a operação e devolve uma proposta a rever que nunca é aplicada"],
        run: Some(crate::ai::ai_command),
    },
    Command {
        name: "kit",
        topic: Topic::Libraries,
        doc: "docs/KIT.md",
        summary: ["list, describe and copy the pieces of the starter kit: libraries, sample designs, user programs and profiles", "lista, describe y copia las piezas del kit de arranque: bibliotecas, diseños de ejemplo, programas de usuario y perfiles", "listet, beschreibt und kopiert die Teile des Starterkits: Bibliotheken, Beispielentwürfe, Benutzerprogramme und Profile", "liste, décrit et copie les éléments du kit de démarrage : bibliothèques, exemples de conception, programmes utilisateur et profils", "elenca, descrive e copia gli elementi del kit iniziale: librerie, progetti di esempio, programmi utente e profili", "スターターキットの項目（ライブラリ、設計例、ユーザープログラム、プロファイル）の一覧・詳細・コピー", "列出、说明并复制入门套件中的内容：库、示例设计、用户程序和配置文件", "lista, descreve e copia as peças do kit inicial: bibliotecas, projetos de exemplo, programas de utilizador e perfis"],
        run: Some(crate::kit::kit_command),
    },
    Command {
        name: "route",
        topic: Topic::Board,
        doc: "docs/ROUTE.md",
        summary: ["route between two elements of a net at 0, 45 and 90 degrees", "rutea entre dos elementos de una red a 0, 45 y 90 grados", "verlegt zwischen zwei Elementen eines Netzes in 0, 45 und 90 Grad", "route entre deux éléments d'un réseau à 0, 45 et 90 degrés", "instrada tra due elementi di una rete a 0, 45 e 90 gradi", "ネットの 2 点間を 0・45・90 度で配線する", "在网络的两个元素之间以 0、45、90 度布线", "encaminha entre dois elementos de uma rede a 0, 45 e 90 graus"],
        run: Some(crate::route::route_command),
    },
    Command {
        name: "ratsnest",
        topic: Topic::Board,
        doc: "docs/ROUTE.md",
        summary: ["list the connections still to be routed", "lista las conexiones que faltan por rutar", "listet die noch zu verlegenden Verbindungen auf", "liste les connexions restant à router", "elenca i collegamenti ancora da instradare", "未配線の接続を一覧にする", "列出尚未布线的连接", "lista as ligações que faltam encaminhar"],
        run: Some(crate::route::ratsnest_command),
    },
    Command {
        name: "autoroute",
        topic: Topic::Board,
        doc: "docs/AUTOROUTE.md",
        summary: ["routing through an external autorouter by Specctra DSN and SES files", "ruteo con un autorouter externo mediante ficheros Specctra DSN y SES", "Verlegen mit einem externen Autorouter über Specctra-DSN- und SES-Dateien", "routage avec un autorouteur externe par fichiers Specctra DSN et SES", "instradamento con un autorouter esterno tramite file Specctra DSN e SES", "Specctra の DSN／SES ファイルによる外部オートルータでの配線", "通过 Specctra DSN 和 SES 文件使用外部自动布线器", "encaminhamento com um autorouter externo por ficheiros Specctra DSN e SES"],
        run: Some(crate::autoroute::autoroute_command),
    },
    Command {
        name: "gerber-import",
        topic: Topic::Formats,
        doc: "docs/GERBER_IMPORT.md",
        summary: ["read Gerber and Excellon files back into a board", "lee ficheros Gerber y Excellon y los vuelve a una placa", "liest Gerber- und Excellon-Dateien zurück in eine Platine", "relit des fichiers Gerber et Excellon dans une carte", "rilegge file Gerber ed Excellon in una scheda", "Gerber と Excellon のファイルを基板として読み戻す", "把 Gerber 和 Excellon 文件读回电路板", "lê ficheiros Gerber e Excellon de volta para uma placa"],
        run: Some(crate::gerber_import::gerber_import_command),
    },
    Command {
        name: "gerber-check",
        topic: Topic::Manufacturing,
        doc: "docs/GERBER_IMPORT.md",
        summary: ["check the structure of Gerber and Excellon files", "comprueba la estructura de ficheros Gerber y Excellon", "prüft den Aufbau von Gerber- und Excellon-Dateien", "vérifie la structure de fichiers Gerber et Excellon", "controlla la struttura di file Gerber ed Excellon", "Gerber と Excellon ファイルの構造を検査する", "检查 Gerber 和 Excellon 文件的结构", "verifica a estrutura de ficheiros Gerber e Excellon"],
        run: Some(crate::gerber_check::gerber_check_command),
    },
    Command {
        name: "odb-import",
        topic: Topic::Formats,
        doc: "docs/GERBER_IMPORT.md",
        summary: ["read an ODB++ job from its archive", "lee un trabajo ODB++ desde su archivo", "liest einen ODB++-Auftrag aus seinem Archiv", "lit un travail ODB++ depuis son archive", "legge un job ODB++ dal suo archivio", "ODB++ ジョブをアーカイブから読み込む", "从压缩包读取 ODB++ 作业", "lê um trabalho ODB++ a partir do seu ficheiro"],
        run: Some(crate::odb_import::odb_import_command),
    },
    Command {
        name: "altium-import",
        topic: Topic::Formats,
        doc: "docs/ALTIUM.md",
        summary: ["read an Altium Designer board (.PcbDoc), footprint library (.PcbLib) or schematic sheet (.SchDoc) into the design model", "lee una placa (.PcbDoc), una biblioteca de huellas (.PcbLib) o una hoja de esquema (.SchDoc) de Altium Designer en el modelo de diseño", "liest eine Platine (.PcbDoc), eine Footprint-Bibliothek (.PcbLib) oder ein Schaltplanblatt (.SchDoc) von Altium Designer in das Entwurfsmodell", "lit une carte (.PcbDoc), une bibliothèque d'empreintes (.PcbLib) ou une feuille de schéma (.SchDoc) d'Altium Designer dans le modèle de conception", "legge una scheda (.PcbDoc), una libreria di impronte (.PcbLib) o un foglio di schema (.SchDoc) di Altium Designer nel modello di progetto", "Altium Designer の基板（.PcbDoc）、フットプリントライブラリ（.PcbLib）、回路図シート（.SchDoc）を設計モデルに読み込む", "把 Altium Designer 的电路板（.PcbDoc）、封装库（.PcbLib）或原理图页（.SchDoc）读入设计模型", "lê uma placa (.PcbDoc), uma biblioteca de pegadas (.PcbLib) ou uma folha de esquema (.SchDoc) do Altium Designer para o modelo de projeto"],
        run: Some(crate::altium_import::altium_import_command),
    },
    Command {
        name: "panel",
        topic: Topic::Manufacturing,
        doc: "docs/PANEL.md",
        summary: ["lay boards out in a panel with gaps, tabs, V-score, fiducials and tooling holes", "dispone placas en un panel con huecos, puentes, corte en V, fiduciales y taladros de herramienta", "ordnet Platinen im Nutzen mit Spalten, Stegen, Ritzen, Passmarken und Werkzeuglöchern an", "dispose des cartes en panneau avec espaces, ponts, rainure en V, mires et trous d'outillage", "dispone schede in un pannello con spazi, ponticelli, taglio a V, fiducial e fori di riferimento", "隙間・タブ・Vカット・フィデューシャル・工具穴付きで基板をパネルに面付けする", "把电路板拼成带间隙、连接桥、V 形槽、定位点和工具孔的拼板", "dispõe placas num painel com folgas, pontes, corte em V, marcas fiduciais e furos de ferramenta"],
        run: Some(crate::panel::panel_command),
    },
    Command {
        name: "print",
        topic: Topic::Manufacturing,
        doc: "docs/PRINT.md",
        summary: ["print schematics, assembly plans and layers as SVG or PDF", "imprime esquemas, planos de montaje y capas como SVG o PDF", "druckt Schaltpläne, Bestückungspläne und Lagen als SVG oder PDF", "imprime schémas, plans d'assemblage et couches en SVG ou PDF", "stampa schemi, piani di montaggio e livelli come SVG o PDF", "回路図・実装図・各層を SVG または PDF で出力する", "把原理图、装配图和各层打印为 SVG 或 PDF", "imprime esquemas, planos de montagem e camadas em SVG ou PDF"],
        run: Some(crate::print::print_command),
    },
    Command {
        name: "dxf-import",
        topic: Topic::Formats,
        doc: "docs/DXF.md",
        summary: ["make the outline of a board from the contours of a DXF drawing", "crea el contorno de una placa a partir de los contornos de un dibujo DXF", "erstellt den Platinenumriss aus den Konturen einer DXF-Zeichnung", "crée le contour d'une carte à partir des contours d'un dessin DXF", "crea il contorno di una scheda dai contorni di un disegno DXF", "DXF 図面の輪郭から基板外形を作る", "根据 DXF 图纸的轮廓生成板框", "cria o contorno de uma placa a partir dos contornos de um desenho DXF"],
        run: Some(crate::dxf_import::dxf_import_command),
    },
    Command {
        name: "dxf-export",
        topic: Topic::Formats,
        doc: "docs/DXF.md",
        summary: ["write a board or a panel as a DXF drawing", "escribe una placa o un panel como dibujo DXF", "schreibt eine Platine oder einen Nutzen als DXF-Zeichnung", "écrit une carte ou un panneau en dessin DXF", "scrive una scheda o un pannello come disegno DXF", "基板またはパネルを DXF 図面として書き出す", "把电路板或拼板写成 DXF 图纸", "escreve uma placa ou um painel como desenho DXF"],
        run: Some(crate::dxf_export::dxf_export_command),
    },
    Command {
        name: "enclosure",
        topic: Topic::Manufacturing,
        doc: "docs/ENCLOSURE.md",
        summary: ["check a board against the box of its enclosure", "comprueba una placa frente a la caja de su carcasa", "prüft eine Platine gegen den Raum ihres Gehäuses", "vérifie une carte par rapport à la boîte de son boîtier", "controlla una scheda rispetto al volume del suo contenitore", "基板を筐体の空間と照合する", "对照外壳的空间检查电路板", "verifica uma placa face à caixa do seu invólucro"],
        run: Some(crate::enclosure::enclosure_command),
    },
    Command {
        name: "perf",
        topic: Topic::Board,
        doc: "docs/SPATIAL.md",
        summary: ["complexity benchmarks of the spatial indexes on large boards", "pruebas de complejidad de los índices espaciales en placas grandes", "Komplexitätstests der räumlichen Indizes auf großen Platinen", "tests de complexité des index spatiaux sur de grandes cartes", "prove di complessità degli indici spaziali su schede grandi", "大きな基板での空間インデックスの計算量テスト", "大型电路板上空间索引的复杂度基准测试", "testes de complexidade dos índices espaciais em placas grandes"],
        run: Some(crate::perf::perf_command),
    },
    Command {
        name: "sim",
        topic: Topic::Simulation,
        doc: "docs/SIM.md",
        summary: ["simulate a circuit: operating point, DC, AC, transient, steps, measures, Monte Carlo", "simula un circuito: punto de trabajo, CC, CA, transitorio, barridos, medidas, Monte Carlo", "simuliert eine Schaltung: Arbeitspunkt, DC, AC, Transient, Läufe, Messungen, Monte Carlo", "simule un circuit : point de repos, continu, alternatif, transitoire, pas, mesures, Monte Carlo", "simula un circuito: punto di lavoro, DC, AC, transitorio, passi, misure, Monte Carlo", "回路のシミュレーション：動作点、DC、AC、過渡、ステップ、測定、モンテカルロ", "电路仿真：工作点、直流、交流、瞬态、步进、测量、蒙特卡洛", "simula um circuito: ponto de funcionamento, CC, CA, transitório, passos, medidas, Monte Carlo"],
        run: Some(crate::sim::sim_command),
    },
    Command {
        name: "netlist",
        topic: Topic::Simulation,
        doc: "docs/NETLIST.md",
        summary: ["make the simulation netlist of a schematic from a table of models", "crea la netlist de simulación de un esquema a partir de una tabla de modelos", "erstellt die Simulations-Netzliste eines Schaltplans aus einer Modelltabelle", "crée la netlist de simulation d'un schéma à partir d'une table de modèles", "crea la netlist di simulazione di uno schema da una tabella di modelli", "モデル表から回路図のシミュレーション用ネットリストを作る", "根据模型表生成原理图的仿真网表", "cria a netlist de simulação de um esquema a partir de uma tabela de modelos"],
        run: Some(crate::netlist::netlist_command),
    },
    Command {
        name: "supply",
        topic: Topic::Simulation,
        doc: "docs/SIM_ADVANCED.md",
        summary: ["design a buck or a mains flyback supply from a specification, with the limits of each figure", "diseña una fuente reductora o flyback de red a partir de una especificación, con los límites de cada cifra", "entwirft ein Abwärts- oder Netz-Sperrwandlernetzteil aus einer Vorgabe, mit den Grenzen jedes Werts", "conçoit une alimentation abaisseuse ou flyback secteur d'après un cahier des charges, avec les limites de chaque valeur", "progetta un alimentatore buck o flyback da rete a partire da una specifica, con i limiti di ogni valore", "仕様から降圧電源または商用フライバック電源を設計し、各値の適用限界を示す", "按规格设计降压或市电反激电源，并给出每个数值的适用范围", "projeta uma fonte redutora ou flyback de rede a partir de uma especificação, com os limites de cada valor"],
        run: Some(crate::supply::supply_command),
    },
    Command {
        name: "hier",
        topic: Topic::Schematic,
        doc: "docs/HIERARCHY.md",
        summary: ["hierarchy of sheets, instances and buses of a schematic", "jerarquía de hojas, instancias y buses de un esquema", "Hierarchie der Blätter, Instanzen und Busse eines Schaltplans", "hiérarchie des feuilles, instances et bus d'un schéma", "gerarchia di fogli, istanze e bus di uno schema", "回路図のシート階層、インスタンス、バス", "原理图的图页层次、实例和总线", "hierarquia de folhas, instâncias e barramentos de um esquema"],
        run: Some(crate::hier::hier_command),
    },
    Command {
        name: "schedit",
        topic: Topic::Schematic,
        doc: "docs/SCHEMATIC_EDIT.md",
        summary: ["edit a schematic with reversible operations and the rule check after each change", "edita un esquema con operaciones reversibles y la comprobación tras cada cambio", "bearbeitet einen Schaltplan mit umkehrbaren Operationen und Regelprüfung nach jeder Änderung", "édite un schéma avec des opérations réversibles et la vérification après chaque changement", "modifica uno schema con operazioni reversibili e controllo dopo ogni modifica", "元に戻せる操作で回路図を編集し、変更ごとにルールを検査する", "用可撤销的操作编辑原理图，每次修改后做规则检查", "edita um esquema com operações reversíveis e a verificação após cada alteração"],
        run: Some(crate::schedit::schedit_command),
    },
    Command {
        name: "boardedit",
        topic: Topic::Board,
        doc: "docs/BOARD_EDIT.md",
        summary: ["edit a board with reversible operations: move, route, pairs, push and shove, zones", "edita una placa con operaciones reversibles: mover, rutear, pares, empujar, zonas", "bearbeitet eine Platine mit umkehrbaren Operationen: Verschieben, Verlegen, Paare, Schieben, Flächen", "édite une carte avec des opérations réversibles : déplacer, router, paires, pousser, zones", "modifica una scheda con operazioni reversibili: sposta, instrada, coppie, spingi, zone", "元に戻せる操作で基板を編集する：移動、配線、ペア、押し退け、ゾーン", "用可撤销的操作编辑电路板：移动、布线、差分对、推挤、铜区", "edita uma placa com operações reversíveis: mover, encaminhar, pares, empurrar, zonas"],
        run: Some(crate::boardedit::boardedit_command),
    },
    Command {
        name: "pairs",
        topic: Topic::Signal,
        doc: "docs/DIFFPAIRS.md",
        summary: ["check the differential pairs of a board: gap, symmetry, lengths, vias, impedance", "comprueba los pares diferenciales de una placa: separación, simetría, longitudes, vías, impedancia", "prüft die Differenzialpaare einer Platine: Abstand, Symmetrie, Längen, Vias, Impedanz", "vérifie les paires différentielles d'une carte : écart, symétrie, longueurs, vias, impédance", "controlla le coppie differenziali di una scheda: distanza, simmetria, lunghezze, via, impedenza", "基板の差動ペアを検査する：間隔、対称性、長さ、ビア、インピーダンス", "检查电路板的差分对：间距、对称性、长度、过孔、阻抗", "verifica os pares diferenciais de uma placa: separação, simetria, comprimentos, vias, impedância"],
        run: Some(crate::pairs::pairs_command),
    },
    Command {
        name: "libedit",
        topic: Topic::Libraries,
        doc: "docs/LIBRARY_EDIT.md",
        summary: ["edit an EAGLE library with a file of operations and check it", "edita una biblioteca EAGLE con un fichero de operaciones y la comprueba", "bearbeitet eine EAGLE-Bibliothek mit einer Operationsdatei und prüft sie", "édite une bibliothèque EAGLE avec un fichier d'opérations et la vérifie", "modifica una libreria EAGLE con un file di operazioni e la controlla", "操作ファイルで EAGLE ライブラリを編集し、検査する", "用操作文件编辑 EAGLE 库并检查", "edita uma biblioteca EAGLE com um ficheiro de operações e verifica-a"],
        run: Some(crate::libedit::libedit_command),
    },
    Command {
        name: "ipc",
        topic: Topic::Libraries,
        doc: "docs/IPC_LIBRARY.md",
        summary: ["own library of footprints by the method of IPC-7351B, with three density levels", "biblioteca propia de huellas por el método de IPC-7351B, con tres niveles de densidad", "eigene Footprint-Bibliothek nach IPC-7351B mit drei Dichtestufen", "bibliothèque propre d'empreintes selon IPC-7351B, avec trois niveaux de densité", "libreria propria di impronte con il metodo IPC-7351B, con tre livelli di densità", "IPC-7351B の方法による独自フットプリントライブラリ（3 段階の密度）", "按 IPC-7351B 方法建立的自有封装库，含三个密度等级", "biblioteca própria de footprints pelo método IPC-7351B, com três níveis de densidade"],
        run: Some(crate::ipclib::ipc_command),
    },
    Command {
        name: "libindex",
        topic: Topic::Libraries,
        doc: "docs/LIBINDEX.md",
        summary: ["index many EAGLE and KiCad libraries and judge each footprint and symbol", "indexa muchas bibliotecas EAGLE y KiCad y juzga cada huella y símbolo", "indiziert viele EAGLE- und KiCad-Bibliotheken und beurteilt jeden Footprint und jedes Symbol", "indexe de nombreuses bibliothèques EAGLE et KiCad et juge chaque empreinte et symbole", "indicizza molte librerie EAGLE e KiCad e giudica ogni impronta e simbolo", "多数の EAGLE／KiCad ライブラリを索引化し、各フットプリントとシンボルを評価する", "为大量 EAGLE 和 KiCad 库建立索引，并评估每个封装和符号", "indexa muitas bibliotecas EAGLE e KiCad e avalia cada footprint e símbolo"],
        run: Some(crate::ipclib::libindex_command),
    },
    Command {
        name: "footprint",
        topic: Topic::Libraries,
        doc: "docs/LIBRARY_EDIT.md",
        summary: ["make a footprint from parameters (chip, SOIC, TSSOP, QFN, QFP, DIP, header)", "crea una huella a partir de parámetros (chip, SOIC, TSSOP, QFN, QFP, DIP, regleta)", "erstellt einen Footprint aus Parametern (Chip, SOIC, TSSOP, QFN, QFP, DIP, Stiftleiste)", "crée une empreinte à partir de paramètres (puce, SOIC, TSSOP, QFN, QFP, DIP, barrette)", "crea un'impronta da parametri (chip, SOIC, TSSOP, QFN, QFP, DIP, strip)", "パラメータからフットプリントを作る（チップ、SOIC、TSSOP、QFN、QFP、DIP、ヘッダ）", "根据参数生成封装（贴片、SOIC、TSSOP、QFN、QFP、DIP、排针）", "cria um footprint a partir de parâmetros (chip, SOIC, TSSOP, QFN, QFP, DIP, barra de pinos)"],
        run: Some(crate::libedit::footprint_command),
    },
    Command {
        name: "zones",
        topic: Topic::Board,
        doc: "docs/ZONES.md",
        summary: ["fill copper zones with clearances, thermal relief and islands", "rellena zonas de cobre con separaciones, alivio térmico e islas", "füllt Kupferflächen mit Abständen, Wärmefallen und Inseln", "remplit des zones de cuivre avec dégagements, thermiques et îlots", "riempie zone di rame con distanze, relief termici e isole", "クリアランス、サーマルリリーフ、島付きで銅箔ゾーンを塗りつぶす", "填充铜区，含间距、热焊盘和孤岛处理", "preenche zonas de cobre com afastamentos, alívio térmico e ilhas"],
        run: Some(crate::zones::zones_command),
    },
    Command {
        name: "lengths",
        topic: Topic::Signal,
        doc: "docs/LENGTHS.md",
        summary: ["lengths and delays of nets and pairs, and matching groups", "longitudes y retardos de redes y pares, y grupos de igualación", "Längen und Laufzeiten von Netzen und Paaren sowie Abgleichgruppen", "longueurs et retards des réseaux et paires, et groupes d'égalisation", "lunghezze e ritardi di reti e coppie, e gruppi di allineamento", "ネットとペアの長さ・遅延、および長さ合わせグループ", "网络和差分对的长度与延迟，以及等长组", "comprimentos e atrasos de redes e pares, e grupos de igualação"],
        run: Some(crate::lengths::lengths_command),
    },
    Command {
        name: "si",
        topic: Topic::Signal,
        doc: "docs/SI.md",
        summary: ["signal integrity estimates: crosstalk, reflections, terminations, eye, return path", "estimaciones de integridad de señal: diafonía, reflexiones, terminaciones, ojo, retorno", "Signalintegritäts-Schätzungen: Übersprechen, Reflexionen, Abschlüsse, Auge, Rückweg", "estimations d'intégrité du signal : diaphonie, réflexions, terminaisons, œil, retour", "stime di integrità del segnale: diafonia, riflessioni, terminazioni, occhio, ritorno", "シグナルインテグリティの見積り：クロストーク、反射、終端、アイ、リターンパス", "信号完整性估算：串扰、反射、端接、眼图、回流路径", "estimativas de integridade de sinal: diafonia, reflexões, terminações, olho, retorno"],
        run: Some(crate::si::si_command),
    },
    Command {
        name: "field2d",
        topic: Topic::Signal,
        doc: "docs/FIELD2D.md",
        summary: ["impedance, permittivity, inductance and coupling of a line by a two-dimensional field solver, against the closed formulas", "impedancia, permitividad, inductancia y acoplamiento de una línea con un solucionador de campo bidimensional, frente a las fórmulas cerradas", "Impedanz, Permittivität, Induktivität und Kopplung einer Leitung mit einem zweidimensionalen Feldlöser, im Vergleich zu den geschlossenen Formeln", "impédance, permittivité, inductance et couplage d'une ligne par un solveur de champ bidimensionnel, comparés aux formules fermées", "impedenza, permittività, induttanza e accoppiamento di una linea con un risolutore di campo bidimensionale, confrontati con le formule chiuse", "二次元電界ソルバーによる線路のインピーダンス・誘電率・インダクタンス・結合（閉形式の式との比較付き）", "用二维场求解器计算线路的阻抗、介电常数、电感和耦合，并与封闭公式比较", "impedância, permitividade, indutância e acoplamento de uma linha com um resolvedor de campo bidimensional, comparados com as fórmulas fechadas"],
        run: Some(crate::field2d::field2d_command),
    },
    Command {
        name: "stats",
        topic: Topic::Board,
        doc: "docs/STATS.md",
        summary: ["statistics of a board: copper of each layer, drills by diameter, counts, area and density", "estadísticas de una placa: cobre de cada capa, taladros por diámetro, recuentos, área y densidad", "Statistik einer Platine: Kupfer je Lage, Bohrungen nach Durchmesser, Zählungen, Fläche und Dichte", "statistiques d'une carte : cuivre de chaque couche, perçages par diamètre, comptages, surface et densité", "statistiche di una scheda: rame di ogni strato, fori per diametro, conteggi, area e densità", "基板の統計：層ごとの銅、径別のドリル、個数、面積、密度", "电路板统计：各层铜面积、按孔径统计钻孔、数量、面积与密度", "estatísticas de uma placa: cobre de cada camada, furos por diâmetro, contagens, área e densidade"],
        run: Some(crate::stats::stats_command),
    },
    Command {
        name: "testpoints",
        topic: Topic::Manufacturing,
        doc: "docs/TESTPOINTS.md",
        summary: ["test points of a board and the nets that no probe can reach", "puntos de prueba de una placa y redes a las que ninguna sonda llega", "Testpunkte einer Platine und Netze, die keine Nadel erreicht", "points de test d'une carte et réseaux qu'aucune sonde n'atteint", "punti di test di una scheda e reti che nessuna sonda raggiunge", "基板のテストポイントと、プローブが届かないネット", "电路板测试点及探针无法接触的网络", "pontos de teste de uma placa e redes que nenhuma sonda alcança"],
        run: Some(crate::testpoints::testpoints_command),
    },
    Command {
        name: "nets",
        topic: Topic::Manufacturing,
        doc: "docs/NETS.md",
        summary: ["the nets of a board as a text netlist, and a netlist file compared with the board", "las redes de una placa como lista de redes de texto, y un archivo de lista de redes comparado con la placa", "die Netze einer Platine als Text-Netzliste und der Vergleich einer Netzlistendatei mit der Platine", "les réseaux d'une carte en liste de réseaux texte, et un fichier de liste de réseaux comparé à la carte", "le reti di una scheda come lista di reti di testo e un file di lista di reti confrontato con la scheda", "基板のネットをテキストのネットリストとして出力し、ネットリストファイルを基板と比較する", "将电路板的网络输出为文本网表，并将网表文件与电路板比较", "as redes de uma placa como lista de redes de texto, e um ficheiro de lista de redes comparado com a placa"],
        run: Some(crate::nets::nets_command),
    },
    Command {
        name: "ipc2581",
        topic: Topic::Manufacturing,
        doc: "docs/IPC2581.md",
        summary: ["write a board as an IPC-2581 file (layers, outline, pads, vias, tracks, nets, a basic bill of materials) or read one (--read: layers, stack-up, holes, parts, nets)", "escribe una placa como archivo IPC-2581 (capas, contorno, pads, vías, pistas, redes, lista de materiales básica) o lee uno (--read: capas, apilado, taladros, piezas, redes)", "schreibt eine Platine als IPC-2581-Datei (Lagen, Kontur, Pads, Durchkontaktierungen, Leiterbahnen, Netze, einfache Stückliste) oder liest eine (--read: Lagen, Aufbau, Bohrungen, Bauteile, Netze)", "écrit une carte en fichier IPC-2581 (couches, contour, pastilles, vias, pistes, réseaux, nomenclature de base) ou en lit un (--read : couches, empilage, perçages, composants, réseaux)", "scrive una scheda come file IPC-2581 (strati, contorno, piazzole, via, piste, reti, distinta base semplice) o ne legge uno (--read: strati, stack-up, fori, componenti, reti)", "基板を IPC-2581 ファイルとして書き出す（層、外形、パッド、ビア、配線、ネット、簡易部品表）、または読み込む（--read：層、スタックアップ、穴、部品、ネット）", "将电路板写成 IPC-2581 文件（层、轮廓、焊盘、过孔、走线、网络、基本物料清单），或读取一个（--read：层、叠层、孔、元件、网络）", "escreve uma placa como ficheiro IPC-2581 (camadas, contorno, pastilhas, vias, pistas, redes, lista de materiais básica) ou lê um (--read: camadas, empilhamento, furos, peças, redes)"],
        run: Some(crate::ipc2581::ipc2581_command),
    },
    Command {
        name: "server",
        topic: Topic::Manufacturing,
        doc: "docs/SERVER.md",
        summary: ["report of a board made by the station of EH3D-SERVER: rules, drilling, parts list and inspection", "informe de una placa hecho por la estación de EH3D-SERVER: reglas, taladrado, lista de piezas e inspección", "Bericht einer Platine von der Station von EH3D-SERVER: Regeln, Bohren, Teileliste und Prüfung", "rapport d'une carte fait par la station d'EH3D-SERVER : règles, perçage, liste des pièces et inspection", "rapporto di una scheda fatto dalla stazione di EH3D-SERVER: regole, foratura, elenco dei componenti e ispezione", "EH3D-SERVER のステーションによる基板レポート：ルール、穴あけ、部品表、検査", "由 EH3D-SERVER 的工位生成的电路板报告：规则、钻孔、元件清单和检验", "relatório de uma placa feito pela estação do EH3D-SERVER: regras, furação, lista de peças e inspeção"],
        run: Some(crate::server::server_command),
    },
    Command {
        name: "boarddiff",
        topic: Topic::Board,
        doc: "docs/BOARDDIFF.md",
        summary: ["compare two revisions of a board: parts, nets, pins, copper, vias, zones and outline", "compara dos revisiones de una placa: piezas, redes, pines, cobre, vías, zonas y contorno", "vergleicht zwei Revisionen einer Platine: Bauteile, Netze, Pins, Kupfer, Durchkontaktierungen, Zonen und Umriss", "compare deux révisions d'une carte : composants, réseaux, broches, cuivre, vias, zones et contour", "confronta due revisioni di una scheda: componenti, reti, pin, rame, via, zone e contorno", "基板の 2 つのリビジョンを比較：部品、ネット、ピン、銅、ビア、ゾーン、外形", "比较电路板的两个版本：元件、网络、引脚、铜、过孔、敷铜区和板框", "compara duas revisões de uma placa: peças, redes, pinos, cobre, vias, zonas e contorno"],
        run: Some(crate::boarddiff::boarddiff_command),
    },
    Command {
        name: "thermal",
        topic: Topic::Board,
        doc: "docs/THERMAL.md",
        summary: ["temperature rise of the tracks and vias of each net from its current (IPC-2221 fit and convection model)", "subida de temperatura de las pistas y vías de cada red según su corriente (ajuste de IPC-2221 y modelo de convección)", "Temperaturerhöhung der Leiterbahnen und Durchkontaktierungen jedes Netzes aus seinem Strom (IPC-2221-Näherung und Konvektionsmodell)", "élévation de température des pistes et des vias de chaque réseau selon son courant (ajustement IPC-2221 et modèle de convection)", "aumento di temperatura di piste e via di ogni rete in base alla sua corrente (approssimazione IPC-2221 e modello di convezione)", "各ネットの電流による配線とビアの温度上昇（IPC-2221 近似と対流モデル）", "根据各网络电流估算走线和过孔的温升（IPC-2221 拟合与对流模型）", "subida de temperatura das pistas e vias de cada rede a partir da sua corrente (ajuste da IPC-2221 e modelo de convecção)"],
        run: Some(crate::thermal::thermal_command),
    },
    Command {
        name: "eagle-check",
        topic: Topic::Formats,
        doc: "docs/EAGLE_DEEP.md",
        summary: ["what the deep reading of an EAGLE file keeps and what the model would lose", "qué conserva la lectura profunda de un fichero EAGLE y qué perdería el modelo", "was die tiefe Lesung einer EAGLE-Datei behält und was das Modell verlöre", "ce que la lecture approfondie d'un fichier EAGLE garde et ce que le modèle perdrait", "cosa conserva la lettura approfondita di un file EAGLE e cosa perderebbe il modello", "EAGLE ファイルの詳細読み込みで保持される内容と、モデルで失われる内容", "EAGLE 文件的深度读取保留什么，模型会丢失什么", "o que a leitura profunda de um ficheiro EAGLE mantém e o que o modelo perderia"],
        run: Some(crate::eagle_deep::eagle_check_command),
    },
    Command {
        name: "eagle-convert",
        topic: Topic::Formats,
        doc: "docs/EAGLE_DEEP.md",
        summary: ["convert design rules (.dru) and output jobs (.cam) to and from the rule and export files", "convierte reglas (.dru) y trabajos de salida (.cam) a ficheros de reglas y de exportación y viceversa", "wandelt Entwurfsregeln (.dru) und Ausgabejobs (.cam) in Regel- und Exportdateien um und zurück", "convertit règles (.dru) et travaux de sortie (.cam) en fichiers de règles et d'export, et inversement", "converte regole (.dru) e job di uscita (.cam) in file di regole e di esportazione, e viceversa", "デザインルール（.dru）と出力ジョブ（.cam）を、ルール／エクスポートファイルと相互に変換する", "在设计规则（.dru）、输出作业（.cam）与规则、导出文件之间互相转换", "converte regras (.dru) e trabalhos de saída (.cam) para ficheiros de regras e de exportação, e vice-versa"],
        run: Some(crate::eagle_deep::eagle_convert_command),
    },
    Command {
        name: "eagle-import",
        topic: Topic::Formats,
        doc: "docs/EAGLE_DEEP.md",
        summary: ["turn an EAGLE board into a board of the design model", "convierte una placa de EAGLE en una placa del modelo de diseño", "macht aus einer EAGLE-Platine eine Platine des Entwurfsmodells", "transforme une carte EAGLE en une carte du modèle de conception", "trasforma una scheda EAGLE in una scheda del modello di progetto", "EAGLE の基板を設計モデルの基板に変換する", "把 EAGLE 电路板转换为设计模型中的电路板", "transforma uma placa do EAGLE numa placa do modelo de desenho"],
        run: Some(crate::eagle_import::eagle_import_command),
    },
    Command {
        name: "bom",
        topic: Topic::Manufacturing,
        doc: "docs/BOM.md",
        summary: ["bill of materials with prices by quantity break and the cost per board", "lista de materiales con precios por tramo de cantidad y el coste por placa", "Stückliste mit Staffelpreisen und den Kosten je Platine", "nomenclature avec prix par palier de quantité et coût par carte", "distinta base con prezzi per scaglione di quantità e costo per scheda", "数量段ごとの価格付き部品表と基板 1 枚あたりのコスト", "带数量阶梯价格的物料清单及单板成本", "lista de materiais com preços por escalão de quantidade e o custo por placa"],
        run: Some(crate::bom::bom_command),
    },
    Command {
        name: "parts",
        topic: Topic::Libraries,
        doc: "docs/PARTS.md",
        summary: ["local parts base: check, import and export part data", "base local de piezas: comprueba, importa y exporta datos de piezas", "lokale Bauteilbasis: prüft, importiert und exportiert Bauteildaten", "base locale de pièces : vérifie, importe et exporte les données de pièces", "base locale di componenti: controlla, importa ed esporta i dati dei componenti", "ローカルの部品データベース：データの検査・取り込み・書き出し", "本地元件库：检查、导入和导出元件数据", "base local de peças: verifica, importa e exporta dados de peças"],
        run: Some(crate::parts::parts_command),
    },
    Command {
        name: "pnp",
        topic: Topic::Manufacturing,
        doc: "docs/PNP.md",
        summary: ["pick and place files of each face, with rotations and parts not fitted", "ficheros de posicionamiento de cada cara, con rotaciones y piezas no montadas", "Bestückungsdateien je Seite mit Drehungen und unbestückten Teilen", "fichiers de placement de chaque face, avec rotations et pièces non montées", "file di posizionamento di ogni lato, con rotazioni e componenti non montati", "各面の実装位置ファイル（回転・未実装部品の指定付き）", "每个面的贴装坐标文件，含旋转和不贴装元件", "ficheiros de posicionamento de cada face, com rotações e peças não montadas"],
        run: Some(crate::pnp::pnp_command),
    },
    Command {
        name: "stencil",
        topic: Topic::Manufacturing,
        doc: "docs/STENCIL.md",
        summary: ["solder paste stencil openings and their report", "aberturas de la plantilla de pasta de soldar y su informe", "Öffnungen der Lotpastenschablone und ihr Bericht", "ouvertures du pochoir de pâte à braser et leur rapport", "aperture dello stencil per pasta saldante e il relativo rapporto", "はんだペーストのステンシル開口とそのレポート", "锡膏钢网的开口及其报告", "aberturas do estêncil de pasta de soldar e o seu relatório"],
        run: Some(crate::stencil::stencil_command),
    },
    Command {
        name: "fabpack",
        topic: Topic::Manufacturing,
        doc: "docs/FABPACK.md",
        summary: ["the fabrication package of a board in one deterministic zip with a manifest", "el paquete de fabricación de una placa en un zip determinista con manifiesto", "das Fertigungspaket einer Platine als deterministisches Zip mit Manifest", "le paquet de fabrication d'une carte en un zip déterministe avec manifeste", "il pacchetto di fabbricazione di una scheda in uno zip deterministico con manifesto", "基板の製造パッケージを、マニフェスト付きの決定的な zip 1 つにまとめる", "把电路板的制造包打成带清单的确定性 zip", "o pacote de fabrico de uma placa num zip determinista com manifesto"],
        run: Some(crate::fabpack::fabpack_command),
    },
    Command {
        name: "assembly3d",
        topic: Topic::Manufacturing,
        doc: "docs/ASSEMBLY3D.md",
        summary: ["3D assembly of the board with component models: collisions and heights", "montaje 3D de la placa con modelos de componentes: colisiones y alturas", "3D-Bestückung der Platine mit Bauteilmodellen: Kollisionen und Höhen", "assemblage 3D de la carte avec des modèles de composants : collisions et hauteurs", "assemblaggio 3D della scheda con modelli dei componenti: collisioni e altezze", "部品モデルによる基板の 3D アセンブリ：干渉と高さ", "带元件模型的电路板 3D 装配：碰撞与高度", "montagem 3D da placa com modelos de componentes: colisões e alturas"],
        run: Some(crate::assembly3d::assembly3d_command),
    },
    Command {
        name: "oracle",
        topic: Topic::Errors,
        doc: "docs/ORACLE.md",
        summary: ["run the reference cases that check the calculations against published values", "ejecuta los casos de referencia que comprueban los cálculos con valores publicados", "führt die Referenzfälle aus, die die Rechnungen an veröffentlichten Werten prüfen", "exécute les cas de référence qui vérifient les calculs avec des valeurs publiées", "esegue i casi di riferimento che verificano i calcoli con valori pubblicati", "公表値で計算を検証する基準ケースを実行する", "运行用公开数值校验计算的参考用例", "executa os casos de referência que verificam os cálculos com valores publicados"],
        run: Some(crate::oracle::oracle_command),
    },
    Command {
        name: "corpus",
        topic: Topic::Errors,
        doc: "docs/CORPUS.md",
        summary: ["run the own corpus of small hand-written pieces", "ejecuta el corpus propio de piezas pequeñas escritas a mano", "führt das eigene Korpus kleiner handgeschriebener Stücke aus", "exécute le corpus propre de petites pièces écrites à la main", "esegue il corpus proprio di piccoli pezzi scritti a mano", "手書きの小さなファイルからなる独自コーパスを実行する", "运行由手写小文件组成的自有语料库", "executa o corpus próprio de pequenas peças escritas à mão"],
        run: Some(crate::corpus::corpus_command),
    },
    Command {
        name: "view",
        topic: Topic::Board,
        doc: "docs/VIEWER.md",
        summary: ["open a board, a schematic or a panel in the window", "abre una placa, un esquema o un panel en la ventana", "öffnet eine Platine, einen Schaltplan oder einen Nutzen im Fenster", "ouvre une carte, un schéma ou un panneau dans la fenêtre", "apre una scheda, uno schema o un pannello nella finestra", "基板・回路図・パネルをウィンドウで開く", "在窗口中打开电路板、原理图或拼板", "abre uma placa, um esquema ou um painel na janela"],
        run: Some(crate::view::view),
    },
];

/// The command with this name.
pub fn command(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name == name)
}
