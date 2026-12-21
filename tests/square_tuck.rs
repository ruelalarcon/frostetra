use frostetra::tetris::model::rules::GameRules;
use frostetra::tetris::model::{Board, Piece, Rotation};
use frostetra::tetris::movegen::find_moves;

#[test]
fn square_tuck_uses_the_spawn_orientation() {
    let board = Board {
        cols: [31, 0, 7, 103, 127, 127, 255, 63, 63, 127],
        ..Board::default()
    };
    let rules = GameRules {
        spawn_y: 21,
        ..GameRules::default()
    };
    let moves = find_moves(&board, Piece::O, &rules);
    assert!(moves
        .iter()
        .all(|(mv, _)| mv.location.rotation == Rotation::North));
    assert!(moves
        .iter()
        .any(|(mv, _)| (mv.location.x, mv.location.y) == (2, 3)));
}
