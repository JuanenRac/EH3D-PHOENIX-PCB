// =============================================================================
// EH3D-PHOENIX-PCB - crates/eh3d-phoenix-viewer/src/board_text.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// SPDX-License-Identifier: GPL-3.0-or-later
//! The texts of the board editor in the window, in the eight languages of the suite: English,
//! Spanish, German, French, Italian, Japanese, Chinese and European Portuguese. The texts of the
//! older edits of a board are in [`crate::editmsg`].

use eh3d_phoenix_rules::Lang;

use crate::codes::column;

/// A text of the board editor. The order of the variants is the order of the rows of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardMsg {
    /// The title of the panel of the editor.
    EditingTitle,
    /// The button that starts editing the board.
    EditBoard,
    /// The button that goes back to looking at the board.
    StopEditing,
    /// The tool that picks and drags.
    ToolSelect,
    /// The tool that places a component.
    ToolPlace,
    /// The tool that draws tracks.
    ToolRoute,
    /// The tool that puts vias.
    ToolVia,
    /// The tool that deletes.
    ToolDelete,
    /// The tool that tunes the length of a net.
    ToolTune,
    /// The tool that marks a single pad as a test point.
    ToolTestPad,
    /// The tool that draws dimensions.
    ToolDimension,
    /// The button that turns the selected components.
    Rotate,
    /// The button that puts the selected components on the other side.
    Mirror,
    /// The button that locks or unlocks the selected components.
    LockToggle,
    /// The button that marks the pads of the selected components as test points, or takes the
    /// marks off.
    TestPointToggle,
    /// The button that deletes the selection.
    Delete,
    /// The label of the active layer.
    LayerLabel,
    /// The label of the footprint to place.
    FootprintLabel,
    /// The label of the reference of a component.
    RefLabel,
    /// The label of the value of a component.
    ValueLabel,
    /// The label of the length the tune tool asks for.
    TargetLength,
    /// The box that allows 45-degree pieces.
    Diagonal,
    /// The box that makes a corner go first along x.
    CornerFirst,
    /// The label of the grid.
    GridLabel,
    /// The box that turns snapping on.
    SnapToGrid,
    /// The box that turns the rule check after each change on.
    LiveDrc,
    /// The title of the reason an operation was refused.
    Refused,
    /// What follows the number of items selected.
    SelectedCount,
    /// What follows the number of components that are locked.
    LockedCount,
    /// What follows the number of rule errors.
    RuleErrors,
    /// What is shown in place of the number of rule errors while the rules are not checked.
    RulesNotChecked,
    /// What follows the number of connections still to be routed.
    Unrouted,
    /// The label of the length of the lit net.
    NetLength,
    /// The button that finishes the route in progress.
    FinishRoute,
    /// The hint of the select tool.
    HintSelect,
    /// The hint of the place tool.
    HintPlace,
    /// The hint of the route tool.
    HintRoute,
    /// The hint of the via tool.
    HintVia,
    /// The hint of the delete tool.
    HintDelete,
    /// The hint of the tune tool.
    HintTune,
    /// The hint of the test pad tool.
    HintTestPad,
    /// The hint of the dimension tool.
    HintDimension,
    /// The button of the dimension tool that edits a placed dimension without shift.
    EditDimension,
    /// The tool that bends an edge of the outline into an arc.
    ToolArc,
    /// The hint of the arc tool.
    HintArc,
    /// The label of the layers the via tool joins.
    ViaLayers,
    /// The choice of a via that goes through every layer.
    ViaThrough,
    /// The keys of the editor.
    KeysHint,
}

const TABLE: [(BoardMsg, [&str; 8]); BoardMsg::COUNT] = [
    (
        BoardMsg::EditingTitle,
        [
            "Board editor",
            "Editor de placas",
            "Platinen-Editor",
            "Éditeur de cartes",
            "Editor di schede",
            "基板エディタ",
            "电路板编辑器",
            "Editor de placas",
        ],
    ),
    (
        BoardMsg::EditBoard,
        [
            "Edit board",
            "Editar placa",
            "Platine bearbeiten",
            "Modifier la carte",
            "Modifica scheda",
            "基板を編集",
            "编辑电路板",
            "Editar placa",
        ],
    ),
    (
        BoardMsg::StopEditing,
        [
            "Stop editing",
            "Dejar de editar",
            "Bearbeitung beenden",
            "Terminer la modification",
            "Termina modifica",
            "編集を終了",
            "结束编辑",
            "Terminar a edição",
        ],
    ),
    (
        BoardMsg::ToolSelect,
        [
            "Select",
            "Seleccionar",
            "Auswählen",
            "Sélectionner",
            "Seleziona",
            "選択",
            "选择",
            "Selecionar",
        ],
    ),
    (
        BoardMsg::ToolPlace,
        [
            "Place part",
            "Colocar pieza",
            "Bauteil platzieren",
            "Placer un composant",
            "Posiziona componente",
            "部品を配置",
            "放置元件",
            "Colocar componente",
        ],
    ),
    (
        BoardMsg::ToolRoute,
        [
            "Route",
            "Trazar pista",
            "Leiterbahn ziehen",
            "Router une piste",
            "Traccia pista",
            "配線",
            "布线",
            "Traçar pista",
        ],
    ),
    (
        BoardMsg::ToolVia,
        [
            "Via",
            "Vía",
            "Via",
            "Via",
            "Via",
            "ビア",
            "过孔",
            "Via",
        ],
    ),
    (
        BoardMsg::ToolDelete,
        [
            "Delete",
            "Borrar",
            "Löschen",
            "Supprimer",
            "Elimina",
            "削除",
            "删除",
            "Apagar",
        ],
    ),
    (
        BoardMsg::ToolTune,
        [
            "Tune length",
            "Ajustar longitud",
            "Länge abgleichen",
            "Ajuster la longueur",
            "Regola lunghezza",
            "長さ調整",
            "调整长度",
            "Ajustar comprimento",
        ],
    ),
    (
        BoardMsg::ToolTestPad,
        [
            "Test point",
            "Punto de prueba",
            "Testpunkt",
            "Point de test",
            "Punto di test",
            "テストポイント",
            "测试点",
            "Ponto de teste",
        ],
    ),
    (
        BoardMsg::ToolDimension,
        [
            "Dimension",
            "Cota",
            "Bemaßung",
            "Cote",
            "Quota",
            "寸法",
            "尺寸标注",
            "Cota",
        ],
    ),
    (
        BoardMsg::Rotate,
        [
            "Rotate", "Girar", "Drehen", "Pivoter", "Ruota", "回転", "旋转", "Rodar",
        ],
    ),
    (
        BoardMsg::Mirror,
        [
            "Other side",
            "Otra cara",
            "Andere Seite",
            "Autre face",
            "Altro lato",
            "反対面へ",
            "换面",
            "Outra face",
        ],
    ),
    (
        BoardMsg::LockToggle,
        [
            "Lock / unlock",
            "Bloquear / desbloquear",
            "Sperren / entsperren",
            "Verrouiller / déverrouiller",
            "Blocca / sblocca",
            "ロック / 解除",
            "锁定 / 解锁",
            "Bloquear / desbloquear",
        ],
    ),
    (
        BoardMsg::TestPointToggle,
        [
            "Mark / unmark test points",
            "Marcar / desmarcar puntos de prueba",
            "Testpunkte markieren / aufheben",
            "Marquer / démarquer les points de test",
            "Segna / rimuovi punti di test",
            "テストポイントを指定 / 解除",
            "标记 / 取消测试点",
            "Marcar / desmarcar pontos de teste",
        ],
    ),
    (
        BoardMsg::Delete,
        [
            "Delete selection",
            "Borrar selección",
            "Auswahl löschen",
            "Supprimer la sélection",
            "Elimina selezione",
            "選択を削除",
            "删除所选",
            "Apagar seleção",
        ],
    ),
    (
        BoardMsg::LayerLabel,
        [
            "Layer", "Capa", "Lage", "Couche", "Strato", "層", "层", "Camada",
        ],
    ),
    (
        BoardMsg::FootprintLabel,
        [
            "Footprint",
            "Huella",
            "Footprint",
            "Empreinte",
            "Impronta",
            "フットプリント",
            "封装",
            "Pegada",
        ],
    ),
    (
        BoardMsg::RefLabel,
        [
            "Reference",
            "Referencia",
            "Referenz",
            "Référence",
            "Riferimento",
            "参照",
            "位号",
            "Referência",
        ],
    ),
    (
        BoardMsg::ValueLabel,
        [
            "Value", "Valor", "Wert", "Valeur", "Valore", "値", "值", "Valor",
        ],
    ),
    (
        BoardMsg::TargetLength,
        [
            "Target length (mm)",
            "Longitud pedida (mm)",
            "Ziellänge (mm)",
            "Longueur visée (mm)",
            "Lunghezza richiesta (mm)",
            "目標の長さ (mm)",
            "目标长度 (mm)",
            "Comprimento pedido (mm)",
        ],
    ),
    (
        BoardMsg::Diagonal,
        [
            "45-degree pieces",
            "Tramos a 45 grados",
            "45-Grad-Stücke",
            "Tronçons à 45 degrés",
            "Tratti a 45 gradi",
            "45度の線分",
            "45度线段",
            "Troços a 45 graus",
        ],
    ),
    (
        BoardMsg::CornerFirst,
        [
            "Corner along x first",
            "Esquina primero en x",
            "Ecke zuerst entlang x",
            "Coin d'abord selon x",
            "Angolo prima lungo x",
            "角は先にx方向",
            "先沿x方向拐角",
            "Canto primeiro em x",
        ],
    ),
    (
        BoardMsg::GridLabel,
        [
            "Grid (mm)",
            "Rejilla (mm)",
            "Raster (mm)",
            "Grille (mm)",
            "Griglia (mm)",
            "グリッド (mm)",
            "网格 (mm)",
            "Grelha (mm)",
        ],
    ),
    (
        BoardMsg::SnapToGrid,
        [
            "Snap to grid",
            "Ajustar a la rejilla",
            "Am Raster einrasten",
            "Aimanter à la grille",
            "Aggancia alla griglia",
            "グリッドにスナップ",
            "吸附到网格",
            "Ajustar à grelha",
        ],
    ),
    (
        BoardMsg::LiveDrc,
        [
            "Rule check after each change",
            "Comprobar reglas tras cada cambio",
            "Regelprüfung nach jeder Änderung",
            "Vérifier les règles après chaque changement",
            "Verifica regole dopo ogni modifica",
            "変更ごとにルール検査",
            "每次更改后检查规则",
            "Verificar regras após cada alteração",
        ],
    ),
    (
        BoardMsg::Refused,
        [
            "Refused",
            "Rechazado",
            "Abgelehnt",
            "Refusé",
            "Rifiutato",
            "拒否されました",
            "已拒绝",
            "Recusado",
        ],
    ),
    (
        BoardMsg::SelectedCount,
        [
            "selected",
            "seleccionados",
            "ausgewählt",
            "sélectionnés",
            "selezionati",
            "件を選択",
            "项已选",
            "selecionados",
        ],
    ),
    (
        BoardMsg::LockedCount,
        [
            "locked",
            "bloqueados",
            "gesperrt",
            "verrouillés",
            "bloccati",
            "件ロック中",
            "项已锁定",
            "bloqueados",
        ],
    ),
    (
        BoardMsg::RuleErrors,
        [
            "rule errors",
            "errores de reglas",
            "Regelfehler",
            "erreurs de règles",
            "errori di regole",
            "件の規則エラー",
            "个规则错误",
            "erros de regras",
        ],
    ),
    (
        BoardMsg::RulesNotChecked,
        [
            "rules not checked",
            "reglas sin comprobar",
            "Regeln nicht geprüft",
            "règles non vérifiées",
            "regole non controllate",
            "ルール未確認",
            "规则未检查",
            "regras por verificar",
        ],
    ),
    (
        BoardMsg::Unrouted,
        [
            "connections to route",
            "conexiones sin trazar",
            "offene Verbindungen",
            "connexions à router",
            "connessioni da tracciare",
            "件の未配線",
            "条未布线连接",
            "ligações por traçar",
        ],
    ),
    (
        BoardMsg::NetLength,
        [
            "Length of the lit net (mm)",
            "Longitud de la red iluminada (mm)",
            "Länge des markierten Netzes (mm)",
            "Longueur du réseau en surbrillance (mm)",
            "Lunghezza della rete evidenziata (mm)",
            "強調したネットの長さ (mm)",
            "高亮网络的长度 (mm)",
            "Comprimento da rede realçada (mm)",
        ],
    ),
    (
        BoardMsg::FinishRoute,
        [
            "Finish route",
            "Terminar pista",
            "Leiterbahn beenden",
            "Terminer la piste",
            "Termina pista",
            "配線を完了",
            "完成布线",
            "Terminar pista",
        ],
    ),
    (
        BoardMsg::HintSelect,
        [
            "Click to pick, drag a part to move it, drag on empty space to select a rectangle",
            "Clic para elegir, arrastre una pieza para moverla, arrastre en vacío para seleccionar un rectángulo",
            "Klicken zum Wählen, Bauteil ziehen zum Verschieben, auf leerer Fläche ziehen für ein Rechteck",
            "Cliquez pour choisir, faites glisser un composant pour le déplacer, glissez dans le vide pour un rectangle",
            "Clic per scegliere, trascina un componente per spostarlo, trascina nel vuoto per un rettangolo",
            "クリックで選択、部品をドラッグして移動、空白をドラッグで矩形選択",
            "单击选择，拖动元件移动，在空白处拖动可框选",
            "Clique para escolher, arraste um componente para o mover, arraste no vazio para selecionar um retângulo",
        ],
    ),
    (
        BoardMsg::HintPlace,
        [
            "Click to place the chosen footprint",
            "Clic para colocar la huella elegida",
            "Klicken, um das gewählte Footprint zu platzieren",
            "Cliquez pour placer l'empreinte choisie",
            "Clic per posizionare il footprint scelto",
            "クリックで選択したフットプリントを配置",
            "单击放置所选封装",
            "Clique para colocar a pegada escolhida",
        ],
    ),
    (
        BoardMsg::HintRoute,
        [
            "Start on a pad, a track or a via, click each corner, click a pad of the net or press Enter to finish; Space changes the corner",
            "Empiece en un pad, una pista o una vía, pulse cada esquina, pulse un pad de la red o Intro para terminar; Espacio cambia la esquina",
            "Auf einem Pad, einer Bahn oder einem Via beginnen, jede Ecke anklicken, Pad des Netzes anklicken oder Enter zum Beenden; Leertaste wechselt die Ecke",
            "Commencez sur un pad, une piste ou un via, cliquez chaque coin, cliquez un pad du réseau ou Entrée pour finir ; Espace change le coin",
            "Inizia su un pad, una pista o un via, clic su ogni angolo, clic su un pad della rete o Invio per finire; Spazio cambia l'angolo",
            "パッド・配線・ビアから開始し、角ごとにクリック。同じネットのパッドをクリックするかEnterで完了、Spaceで角の向きを切替",
            "从焊盘、走线或过孔开始，逐个拐角单击；单击同网络焊盘或按 Enter 结束；空格键切换拐角方向",
            "Comece num pad, numa pista ou numa via, clique em cada canto, clique num pad da rede ou prima Enter para terminar; Espaço muda o canto",
        ],
    ),
    (
        BoardMsg::HintVia,
        [
            "Click a pad, a track or a via of the net to put a via there",
            "Clic en un pad, una pista o una vía de la red para poner una vía",
            "Pad, Bahn oder Via des Netzes anklicken, um ein Via zu setzen",
            "Cliquez un pad, une piste ou un via du réseau pour y mettre un via",
            "Clic su un pad, una pista o un via della rete per inserire un via",
            "ネットのパッド・配線・ビアをクリックしてビアを追加",
            "单击网络的焊盘、走线或过孔以放置过孔",
            "Clique num pad, numa pista ou numa via da rede para pôr uma via",
        ],
    ),
    (
        BoardMsg::HintDelete,
        [
            "Click a component, a track or a via to delete it",
            "Clic en un componente, una pista o una vía para borrarlo",
            "Bauteil, Bahn oder Via anklicken, um es zu löschen",
            "Cliquez un composant, une piste ou un via pour le supprimer",
            "Clic su un componente, una pista o un via per eliminarlo",
            "部品・配線・ビアをクリックして削除",
            "单击元件、走线或过孔以删除",
            "Clique num componente, numa pista ou numa via para o apagar",
        ],
    ),
    (
        BoardMsg::HintTune,
        [
            "Set the target length, then click a track of the net to add meanders",
            "Fije la longitud pedida y pulse una pista de la red para añadir meandros",
            "Ziellänge einstellen, dann eine Bahn des Netzes anklicken, um Mäander einzufügen",
            "Réglez la longueur visée puis cliquez une piste du réseau pour ajouter des méandres",
            "Imposta la lunghezza richiesta, poi clic su una pista della rete per aggiungere meandri",
            "目標の長さを設定し、ネットの配線をクリックしてミアンダを追加",
            "设置目标长度，然后单击网络的走线以添加蛇形线",
            "Defina o comprimento pedido e clique numa pista da rede para acrescentar meandros",
        ],
    ),
    (
        BoardMsg::HintTestPad,
        [
            "Click a pad to mark it as a test point; click it again to take the mark off",
            "Pulse un pad para marcarlo como punto de prueba; púlselo de nuevo para quitar la marca",
            "Pad anklicken, um ihn als Testpunkt zu markieren; erneut anklicken hebt die Markierung auf",
            "Cliquez un pad pour le marquer comme point de test ; cliquez-le de nouveau pour retirer la marque",
            "Clic su un pad per segnarlo come punto di test; un altro clic toglie il segno",
            "パッドをクリックしてテストポイントに指定し、もう一度クリックして解除",
            "单击焊盘将其标记为测试点；再次单击取消标记",
            "Clique num pad para o marcar como ponto de teste; clique de novo para retirar a marca",
        ],
    ),
    (
        BoardMsg::HintDimension,
        [
            "Click the two points to measure and then a point of the dimension line (a radius or a diameter: the centre or an end, a point of the circle, and the end of the leader; an angle: the vertex, a point on each ray and a point of the arc) Shift and a click take a point of a dimension that is already there; the next click puts it down; choosing another kind changes it.",
            "Pulse los dos puntos que se miden y después un punto de la línea de cota (radio o diámetro: el centro o un extremo, un punto de la circunferencia y el final de la línea; ángulo: el vértice, un punto de cada lado y un punto del arco) Mayús y clic toman un punto de una cota ya puesta; el clic siguiente lo suelta; elegir otro tipo la cambia.",
            "Die zwei zu messenden Punkte anklicken, dann einen Punkt der Maßlinie (Radius oder Durchmesser: Mittelpunkt oder ein Ende, ein Punkt des Kreises und das Ende der Linie; Winkel: Scheitel, ein Punkt je Schenkel und ein Punkt des Bogens) Umschalt und Klick greifen einen Punkt einer vorhandenen Bemaßung; der nächste Klick setzt ihn ab; eine andere Art zu wählen ändert sie.",
            "Cliquez les deux points à mesurer puis un point de la ligne de cote (rayon ou diamètre : le centre ou une extrémité, un point du cercle et le bout de la ligne ; angle : le sommet, un point de chaque côté et un point de l'arc) Maj et un clic saisissent un point d'une cote existante ; le clic suivant le dépose ; choisir un autre type la change.",
            "Clic sui due punti da misurare e poi su un punto della linea di quota (raggio o diametro: il centro o un estremo, un punto della circonferenza e la fine della linea; angolo: il vertice, un punto per lato e un punto dell'arco) Maiusc e clic prendono un punto di una quota già presente; il clic successivo lo posa; scegliere un altro tipo la cambia.",
            "測る2点をクリックし、次に寸法線上の点をクリック（半径・直径：中心または一端、円上の点、引出線の端。角度：頂点、各辺上の点、円弧上の点）Shiftキーを押しながらクリックすると既存の寸法の点をつかみ、次のクリックで置きます。別の種類を選ぶと寸法の種類が変わります。",
            "单击要测量的两个点，再单击尺寸线上的一点（半径或直径：圆心或一端、圆上一点和引线末端；角度：顶点、每条边上一点和圆弧上一点）按住 Shift 单击可拿起已有尺寸标注的一个点，下次单击放下；选择另一种类型会改变它。",
            "Clique nos dois pontos a medir e depois num ponto da linha de cota (raio ou diâmetro: o centro ou uma extremidade, um ponto da circunferência e o fim da linha; ângulo: o vértice, um ponto de cada lado e um ponto do arco) Shift e um clique pegam num ponto de uma cota já existente; o clique seguinte larga-o; escolher outro tipo muda-a.",
        ],
    ),
    (
        BoardMsg::EditDimension,
        [
            "Edit dimension",
            "Editar cota",
            "Bemaßung bearbeiten",
            "Modifier la cote",
            "Modifica quota",
            "寸法を編集",
            "编辑尺寸标注",
            "Editar cota",
        ],
    ),
    (
        BoardMsg::ToolArc,
        [
            "Arc",
            "Arco",
            "Bogen",
            "Arc",
            "Arco",
            "円弧",
            "圆弧",
            "Arco",
        ],
    ),
    (
        BoardMsg::HintArc,
        [
            "Click an edge of the outline or of an opening, move the pointer to bend it and click again to make the arc; Shift and a click on an arc make it straight",
            "Pulse un borde del contorno o de una abertura, mueva el puntero para curvarlo y pulse de nuevo para hacer el arco; Mayús y clic en un arco lo vuelven recto",
            "Eine Kante der Platinenkontur oder einer Öffnung anklicken, den Zeiger bewegen, um sie zu biegen, und erneut klicken, um den Bogen zu erzeugen; Umschalt und Klick auf einen Bogen macht ihn wieder gerade",
            "Cliquez un bord du contour ou d'une ouverture, déplacez le pointeur pour le courber et cliquez de nouveau pour faire l'arc ; Maj et un clic sur un arc le redressent",
            "Clic su un bordo del contorno o di un'apertura, muovi il puntatore per curvarlo e clic di nuovo per fare l'arco; Maiusc e clic su un arco lo rendono di nuovo dritto",
            "外形または開口部の辺をクリックし、ポインターを動かして曲げ、もう一度クリックして円弧にします。円弧をShiftキーを押しながらクリックすると直線に戻ります",
            "单击板框或开孔的一条边，移动指针使其弯曲，再次单击生成圆弧；按住 Shift 单击圆弧可将其恢复为直线",
            "Clique num bordo do contorno ou de uma abertura, mova o ponteiro para o curvar e clique de novo para fazer o arco; Shift e um clique num arco voltam a endireitá-lo",
        ],
    ),
    (
        BoardMsg::ViaLayers,
        [
            "Layers of the via",
            "Capas de la vía",
            "Lagen des Vias",
            "Couches du via",
            "Livelli del via",
            "ビアのレイヤー",
            "过孔层",
            "Camadas da via",
        ],
    ),
    (
        BoardMsg::ViaThrough,
        [
            "Through (all layers)",
            "Pasante (todas las capas)",
            "Durchgehend (alle Lagen)",
            "Traversant (toutes les couches)",
            "Passante (tutti i livelli)",
            "貫通（全レイヤー）",
            "通孔（所有层）",
            "Passante (todas as camadas)",
        ],
    ),
    (
        BoardMsg::KeysHint,
        [
            "V select, P place, T route, I via, D delete, L tune, R turn, X other side, K lock, Del delete, Ctrl+Z/Y undo, redo",
            "V seleccionar, P colocar, T pista, I vía, D borrar, L ajustar, R girar, X otra cara, K bloquear, Supr borrar, Ctrl+Z/Y deshacer, rehacer",
            "V wählen, P platzieren, T Bahn, I Via, D löschen, L abgleichen, R drehen, X andere Seite, K sperren, Entf löschen, Strg+Z/Y rückgängig, wiederholen",
            "V sélectionner, P placer, T piste, I via, D supprimer, L ajuster, R pivoter, X autre face, K verrouiller, Suppr supprimer, Ctrl+Z/Y annuler, rétablir",
            "V seleziona, P posiziona, T pista, I via, D elimina, L regola, R ruota, X altro lato, K blocca, Canc elimina, Ctrl+Z/Y annulla, ripristina",
            "V 選択、P 配置、T 配線、I ビア、D 削除、L 長さ調整、R 回転、X 反対面、K ロック、Del 削除、Ctrl+Z/Y 元に戻す・やり直し",
            "V 选择，P 放置，T 布线，I 过孔，D 删除，L 调整长度，R 旋转，X 换面，K 锁定，Del 删除，Ctrl+Z/Y 撤销、重做",
            "V selecionar, P colocar, T pista, I via, D apagar, L ajustar, R rodar, X outra face, K bloquear, Del apagar, Ctrl+Z/Y anular, refazer",
        ],
    ),
];

impl BoardMsg {
    /// How many texts there are: one more than the number of the last variant.
    pub const COUNT: usize = BoardMsg::KeysHint as usize + 1;

    /// The text in a language.
    pub fn tr(self, lang: Lang) -> &'static str {
        TABLE[self as usize].1[column(lang)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_are_in_the_order_of_the_variants() {
        for (i, (msg, _)) in TABLE.iter().enumerate() {
            assert_eq!(*msg as usize, i, "{msg:?}");
        }
        assert_eq!(TABLE.len(), BoardMsg::COUNT);
    }

    #[test]
    fn every_text_exists_in_the_eight_languages() {
        for (msg, row) in TABLE.iter() {
            for (i, text) in row.iter().enumerate() {
                assert!(!text.is_empty(), "{msg:?} column {i}");
            }
            for lang in Lang::ALL {
                assert_eq!(msg.tr(lang), row[column(lang)]);
            }
        }
    }

    #[test]
    fn the_japanese_and_chinese_texts_are_in_their_scripts() {
        for (msg, _) in TABLE.iter() {
            for lang in [Lang::Ja, Lang::Zh] {
                assert!(!msg.tr(lang).is_ascii(), "{msg:?} {lang:?}");
            }
        }
    }

    #[test]
    fn portuguese_is_the_portuguese_of_portugal() {
        assert_eq!(BoardMsg::StopEditing.tr(Lang::Pt), "Terminar a edição");
        assert_eq!(BoardMsg::ToolDelete.tr(Lang::Pt), "Apagar");
        for (msg, _) in TABLE.iter() {
            let text = msg.tr(Lang::Pt);
            assert!(!text.contains("arquivo"), "{msg:?}");
            assert!(!text.contains("tela"), "{msg:?}");
            assert!(
                !text.contains("Salvar") && !text.contains("salvo"),
                "{msg:?}"
            );
            assert!(
                !text.contains("deletar") && !text.contains("Deletar"),
                "{msg:?}"
            );
        }
    }

    #[test]
    fn the_other_languages_are_not_copies_of_the_english_text() {
        for msg in [
            BoardMsg::EditBoard,
            BoardMsg::StopEditing,
            BoardMsg::ToolTune,
            BoardMsg::LockToggle,
            BoardMsg::LiveDrc,
            BoardMsg::HintRoute,
        ] {
            for lang in [Lang::Es, Lang::De, Lang::Fr, Lang::It, Lang::Ja, Lang::Zh] {
                assert_ne!(msg.tr(lang), msg.tr(Lang::En), "{msg:?} {lang:?}");
            }
        }
    }
}
