use std::sync::atomic::{self, AtomicBool};

use bumpalo_herd::{Herd, Member};
use enum_map::EnumMap;

use crate::search::map::StateMap;
use crate::search::SearchContext;
use crate::tetris::model::{BoardRepresentation, GameState, Piece, Placement};

use super::{
    update_child, BackpropUpdate, Child, ChildData, Evaluation, LayerCommon, Parent, Parents,
    RootCandidate, SelectResult,
};

pub(super) struct Layer<'bump, E: Evaluation> {
    pub states: StateMap<Node<'bump, E>>,
    pub piece: Piece,
}

pub(super) struct Node<'bump, E: Evaluation> {
    pub parents: Parents<'bump>,
    pub eval: E,
    pub children: Option<&'bump mut [Child<E>]>,
    pub expanding: AtomicBool,
}

impl<'bump, E: Evaluation> Layer<'bump, E> {
    pub fn initialize_root<B: BoardRepresentation>(&self, root: &GameState<B>) {
        let _ = self.states.get_or_insert_with(root, || Node {
            parents: Parents::default(),
            eval: E::default(),
            children: None,
            expanding: AtomicBool::new(false),
        });
    }

    pub fn suggest<B: BoardRepresentation>(&self, state: &GameState<B>) -> Vec<Placement> {
        puffin::profile_function!();
        self.root_candidates(state)
            .first()
            .map_or_else(Vec::new, |child| vec![child.mv])
    }

    pub fn root_candidates<B: BoardRepresentation>(
        &self,
        state: &GameState<B>,
    ) -> Vec<RootCandidate<E>> {
        puffin::profile_function!();
        let node = self.states.get(state).unwrap();
        let Some(children) = &node.children else {
            return vec![];
        };

        children
            .iter()
            .map(|child| RootCandidate {
                mv: child.mv,
                reward: child.reward,
                cached_eval: child.cached_eval,
                center_height: child.center_height,
            })
            .collect()
    }

    pub fn first_move<B: BoardRepresentation>(&self, state: &GameState<B>) -> Option<Placement> {
        let node = self.states.get(state)?;
        Some(node.children.as_ref()?.first()?.mv)
    }

    pub fn select(
        &self,
        game_state: &GameState<impl BoardRepresentation>,
        exploration: f64,
        context: &SearchContext,
    ) -> SelectResult {
        puffin::profile_function!();
        let node = self
            .states
            .get(game_state)
            .expect("Link to non-existent node?");

        let children = match &node.children {
            None => {
                if node.expanding.swap(true, atomic::Ordering::Relaxed) {
                    return SelectResult::Failed;
                } else {
                    return SelectResult::Done;
                }
            }
            Some(children) => children,
        };

        if children.is_empty() {
            return SelectResult::Failed;
        }

        let s = context.gen_f64();
        let i = ((-s.ln() / exploration) % children.len() as f64) as usize;
        SelectResult::Advance(self.piece, children[i].mv)
    }

    pub fn get_eval(&self, raw: u64) -> E {
        self.states.get_raw(raw).unwrap().eval
    }

    pub fn create_node(
        &self,
        bump: &Member<'bump>,
        child: &ChildData<E, impl BoardRepresentation>,
        parent: u64,
        speculation_piece: Piece,
    ) -> E {
        let mut node = self
            .states
            .get_or_insert_with(&child.resulting_state, || Node {
                parents: Parents::default(),
                eval: child.eval,
                children: None,
                expanding: AtomicBool::new(false),
            });
        node.parents.push(
            bump,
            Parent {
                parent,
                mv: child.mv,
                speculation_piece,
            },
        );
        node.eval
    }

    pub fn expand<B: BoardRepresentation>(
        &self,
        herd: &'bump Herd,
        next_layer: &LayerCommon<E>,
        parent_state: GameState<B>,
        children: EnumMap<Piece, Vec<ChildData<E, B>>>,
    ) -> Vec<BackpropUpdate> {
        puffin::profile_function!();
        let mut childs = Vec::with_capacity(children[self.piece].len());

        let parent_index = self.states.index(&parent_state);
        let mut parent = self.states.get_raw_mut(parent_index).unwrap();

        {
            puffin::profile_scope!("create nodes");
            next_layer.kind.create_nodes(
                &children[self.piece],
                parent_index,
                self.piece,
                |child, eval| {
                    childs.push(Child {
                        mv: child.mv,
                        cached_eval: eval + child.reward,
                        reward: child.reward,
                        center_height: child.center_height,
                    });
                },
            );
        }

        childs.sort_by(|a, b| {
            b.cached_eval
                .cmp(&a.cached_eval)
                .then_with(|| a.mv.sort_key().cmp(&b.mv.sort_key()))
        });

        parent.eval = E::average(std::iter::once(childs.first().map(|c| c.cached_eval)));
        parent.children = Some(herd.get().alloc_slice_copy(&childs));

        let mut next = vec![];

        parent.parents.for_each(|link| {
            next.push(BackpropUpdate {
                parent: link.parent,
                mv: link.mv,
                speculation_piece: link.speculation_piece,
                child: parent_index,
            });
        });

        next
    }

    pub fn backprop(
        &self,
        to_update: Vec<BackpropUpdate>,
        next_layer: &LayerCommon<E>,
    ) -> Vec<BackpropUpdate> {
        puffin::profile_function!();
        let mut new_updates = vec![];

        for update in to_update {
            if update.speculation_piece != self.piece {
                continue;
            }

            let mut parent = self.states.get_raw_mut(update.parent).unwrap();
            let child_eval = next_layer.kind.get_eval(update.child);

            let children = parent.children.as_mut().unwrap();

            let is_best = update_child(children, update.mv, child_eval);

            if is_best {
                let eval = children[0].cached_eval;

                if parent.eval != eval {
                    parent.eval = eval;

                    parent.parents.for_each(|link| {
                        new_updates.push(BackpropUpdate {
                            parent: link.parent,
                            mv: link.mv,
                            speculation_piece: link.speculation_piece,
                            child: update.parent,
                        });
                    });
                }
            }
        }

        new_updates
    }
}
