//! Document mutations, following the web editor's semantics
//! (`ElementParent.lierEnfant/delierEnfant`, `supprimer`, conditions handling…).

use super::document::*;

impl Document {
    /// Add a node at the end of `plan` and return its id.
    pub fn add_node(&mut self, plan: PlanId, x: f64, y: f64, kind: Kind) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(Some(Node { plan, x, y, parent: None, kind }));
        if let Some(p) = self.plan_mut(plan) {
            p.elements.push(id);
        }
        id
    }

    pub fn add_plan(&mut self, owner: Option<NodeId>) -> PlanId {
        let id = self.plans.len();
        self.plans.push(Some(Plan { owner, elements: Vec::new() }));
        id
    }

    /// `ElementParent.lierEnfant`.
    ///
    /// * If `child` already hangs on this exact slot, it is unlinked (toggle) and
    ///   `false` is returned.
    /// * If `child` hangs elsewhere, it is moved.
    /// * Linking an element to itself or to one of its descendants is refused, which
    ///   keeps the tree acyclic.
    pub fn link(&mut self, parent: ParentRef, child: NodeId) -> bool {
        if !self.exists(child) || !self.exists(parent.node) || parent.node == child {
            return false;
        }
        if self.children_of(parent).contains(&child) {
            self.unlink(child);
            return false;
        }
        if self.descendants(child).contains(&parent.node) {
            return false;
        }
        if self.children_of_mut(parent).is_none() {
            return false;
        }
        self.unlink(child);
        self.children_of_mut(parent).unwrap().push(child);
        self.node_mut(child).unwrap().parent = Some(parent);
        true
    }

    /// `delierEnfant`: detach `child` from its parent, if any.
    pub fn unlink(&mut self, child: NodeId) {
        let Some(parent) = self.node(child).and_then(|n| n.parent) else { return };
        if let Some(list) = self.children_of_mut(parent) {
            list.retain(|c| *c != child);
        }
        if let Some(n) = self.node_mut(child) {
            n.parent = None;
        }
    }

    /// `delierTousLesEnfants` for one slot.
    pub fn unlink_all(&mut self, parent: ParentRef) {
        for child in self.children_of(parent).to_vec() {
            self.unlink(child);
        }
    }

    /// Unlink the children of every slot of a node.
    pub fn unlink_all_slots(&mut self, id: NodeId) {
        for slot in self.parent_slots(id) {
            self.unlink_all(slot);
        }
    }

    /// `supprimer`: children are detached (not deleted), the element leaves its
    /// parent and its sub-plan disappears with it.
    pub fn delete(&mut self, id: NodeId) {
        let Some(node) = self.node(id) else { return };
        let plan = node.plan;
        let subplan = match &node.kind {
            Kind::Problem(p) => p.subplan,
            _ => None,
        };
        self.unlink_all_slots(id);
        self.unlink(id);
        if let Some(sp) = subplan {
            self.remove_plan(sp);
        }
        if let Some(p) = self.plan_mut(plan) {
            p.elements.retain(|e| *e != id);
        }
        self.nodes[id] = None;
    }

    /// Remove a plan and everything in it (recursively for nested sub-plans).
    pub fn remove_plan(&mut self, plan: PlanId) {
        if plan == MAIN_PLAN {
            return;
        }
        let Some(p) = self.plans.get_mut(plan).and_then(|p| p.take()) else { return };
        for id in p.elements {
            if let Some(Node { kind: Kind::Problem(Problem { subplan: Some(sp), .. }), .. }) = self.node(id) {
                let sp = *sp;
                self.remove_plan(sp);
            }
            self.nodes[id] = None;
        }
        if let Some(owner) = p.owner
            && let Some(prob) = self.problem_mut(owner)
            && prob.subplan == Some(plan)
        {
            prob.subplan = None;
        }
    }

    pub fn move_by(&mut self, id: NodeId, dx: f64, dy: f64) {
        if let Some(n) = self.node_mut(id) {
            n.x += dx;
            n.y += dy;
        }
    }

    pub fn set_position(&mut self, id: NodeId, x: f64, y: f64) {
        if let Some(n) = self.node_mut(id) {
            n.x = x;
            n.y = y;
        }
    }

    /// Move every element of a plan (`toutDeplacer`).
    pub fn move_plan(&mut self, plan: PlanId, dx: f64, dy: f64) {
        for id in self.plan_elements(plan) {
            self.move_by(id, dx, dy);
        }
    }

    /// Bring an element to the end of its plan's list (drawn on top).
    pub fn raise(&mut self, id: NodeId) {
        let Some(plan) = self.node(id).map(|n| n.plan) else { return };
        if let Some(p) = self.plan_mut(plan)
            && let Some(pos) = p.elements.iter().position(|e| *e == id)
            && pos + 1 != p.elements.len()
        {
            p.elements.remove(pos);
            p.elements.push(id);
        }
    }

    // ----- Alternative conditions -------------------------------------------------

    /// Insert an empty condition at `index` (or at the end).
    pub fn insert_condition(&mut self, alt: NodeId, index: Option<usize>) {
        let Some(a) = self.alternative_mut(alt) else { return };
        let at = index.unwrap_or(a.conditions.len()).min(a.conditions.len());
        a.conditions.insert(at, Condition::default());
        self.reindex_branches(alt);
    }

    /// Remove condition `index`; its children are detached. The last condition can't go.
    pub fn remove_condition(&mut self, alt: NodeId, index: usize) -> bool {
        let Some(a) = self.alternative(alt) else { return false };
        if a.conditions.len() <= 1 || index >= a.conditions.len() {
            return false;
        }
        self.unlink_all(ParentRef::new(alt, index));
        self.alternative_mut(alt).unwrap().conditions.remove(index);
        self.reindex_branches(alt);
        true
    }

    /// The "-" triangle: remove the right-most condition whose label is empty.
    pub fn remove_last_empty_condition(&mut self, alt: NodeId) -> bool {
        let Some(a) = self.alternative(alt) else { return false };
        if a.conditions.len() <= 1 {
            return false;
        }
        match a.conditions.iter().rposition(|c| c.label.is_empty()) {
            Some(i) => self.remove_condition(alt, i),
            None => false,
        }
    }

    /// Swap condition `index` with its neighbour (`-1` left, `1` right).
    pub fn shift_condition(&mut self, alt: NodeId, index: usize, direction: isize) -> bool {
        let Some(a) = self.alternative_mut(alt) else { return false };
        let other = index as isize + direction;
        if other < 0 || other as usize >= a.conditions.len() || index >= a.conditions.len() {
            return false;
        }
        a.conditions.swap(index, other as usize);
        self.reindex_branches(alt);
        true
    }

    /// Keep children's `ParentRef.branch` in sync with condition indices.
    fn reindex_branches(&mut self, alt: NodeId) {
        let Some(a) = self.alternative(alt) else { return };
        let updates: Vec<(NodeId, usize)> = a
            .conditions
            .iter()
            .enumerate()
            .flat_map(|(b, c)| c.children.iter().map(move |ch| (*ch, b)))
            .collect();
        for (child, branch) in updates {
            if let Some(n) = self.node_mut(child) {
                n.parent = Some(ParentRef::new(alt, branch));
            }
        }
    }

    // ----- Loops -------------------------------------------------------------------

    /// Turn a loop into a bounded/unbounded one in place, keeping links.
    pub fn set_loop_bounds(&mut self, id: NodeId, bounds: Option<LoopBounds>) {
        if let Some(l) = self.loop_mut(id) {
            l.bounds = bounds;
        }
    }

    /// "Ajouter une condition d'arrêt" on an unbounded loop: a "si" with an exit.
    pub fn add_stop_condition(&mut self, loop_id: NodeId) -> Option<(NodeId, NodeId)> {
        let node = self.node(loop_id)?;
        let (plan, x, y) = (node.plan, node.x, node.y);
        let si = self.add_node(plan, x - 3.0, y + 10.0, Kind::Alternative(Alternative::new_si()));
        let exit = self.add_node(plan, x, y + 15.0, Kind::Exit);
        self.link(ParentRef::new(loop_id, 0), si);
        self.link(ParentRef::new(si, 0), exit);
        Some((si, exit))
    }
}

impl Alternative {
    pub fn new_si() -> Self {
        Self { switch_expression: None, conditions: vec![Condition::default()] }
    }
    pub fn new_switch() -> Self {
        Self { switch_expression: Some(String::new()), conditions: vec![Condition::default()] }
    }
}

/// The kinds the tool bar can create, in tool order (`Editeur._typesElements`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ElementType {
    Problem,
    Procedure,
    Si,
    Switch,
    UnboundedLoop,
    BoundedLoop,
    Exit,
}

impl ElementType {
    pub const ALL: [ElementType; 7] = [
        ElementType::Problem,
        ElementType::Procedure,
        ElementType::Si,
        ElementType::Switch,
        ElementType::UnboundedLoop,
        ElementType::BoundedLoop,
        ElementType::Exit,
    ];

    pub fn new_kind(self) -> Kind {
        match self {
            ElementType::Problem => Kind::Problem(Problem::new(false)),
            ElementType::Procedure => Kind::Problem(Problem::new(true)),
            ElementType::Si => Kind::Alternative(Alternative::new_si()),
            ElementType::Switch => Kind::Alternative(Alternative::new_switch()),
            ElementType::UnboundedLoop => Kind::Loop(Loop { bounds: None, children: vec![] }),
            ElementType::BoundedLoop => {
                Kind::Loop(Loop { bounds: Some(LoopBounds::default()), children: vec![] })
            }
            ElementType::Exit => Kind::Exit,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ElementType::Problem => "Problème",
            ElementType::Procedure => "Procédure",
            ElementType::Si => "Structure Si",
            ElementType::Switch => "Structure Switch",
            ElementType::UnboundedLoop => "Structure itérative",
            ElementType::BoundedLoop => "Structure itérative bornée",
            ElementType::Exit => "Condition de sortie",
        }
    }

    /// Labels of the "Ajouter un élément" context sub-menu.
    pub fn menu_label(self) -> &'static str {
        match self {
            ElementType::Problem => "Problème",
            ElementType::Procedure => "Procédure",
            ElementType::Si => "Structure 'SI'",
            ElementType::Switch => "Structure 'SWITCH'",
            ElementType::UnboundedLoop => "Structure itérative non bornée",
            ElementType::BoundedLoop => "Structure itérative bornée",
            ElementType::Exit => "Instruction d'arrêt",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc_with_two_problems() -> (Document, NodeId, NodeId) {
        let mut d = Document::new();
        let a = d.add_node(MAIN_PLAN, 0.0, 0.0, ElementType::Problem.new_kind());
        let b = d.add_node(MAIN_PLAN, 0.0, 10.0, ElementType::Problem.new_kind());
        (d, a, b)
    }

    #[test]
    fn link_toggle_and_move() {
        let (mut d, a, b) = doc_with_two_problems();
        assert!(d.link(ParentRef::new(a, 0), b));
        assert_eq!(d.children_of(ParentRef::new(a, 0)), &[b]);
        // Linking again toggles off.
        assert!(!d.link(ParentRef::new(a, 0), b));
        assert!(d.node(b).unwrap().parent.is_none());
        // Cycles are refused.
        d.link(ParentRef::new(a, 0), b);
        assert!(!d.link(ParentRef::new(b, 0), a));
    }

    #[test]
    fn delete_detaches_children() {
        let (mut d, a, b) = doc_with_two_problems();
        d.link(ParentRef::new(a, 0), b);
        d.delete(a);
        assert!(!d.exists(a));
        assert!(d.node(b).unwrap().parent.is_none());
        assert_eq!(d.roots(MAIN_PLAN), vec![b]);
    }

    #[test]
    fn conditions_keep_branch_indices() {
        let mut d = Document::new();
        let si = d.add_node(MAIN_PLAN, 0.0, 0.0, ElementType::Si.new_kind());
        let p = d.add_node(MAIN_PLAN, 0.0, 10.0, ElementType::Problem.new_kind());
        d.insert_condition(si, None);
        d.link(ParentRef::new(si, 1), p);
        d.shift_condition(si, 1, -1);
        assert_eq!(d.node(p).unwrap().parent, Some(ParentRef::new(si, 0)));
        d.alternative_mut(si).unwrap().conditions[0].label = "x".into();
        assert!(d.remove_last_empty_condition(si));
        assert_eq!(d.alternative(si).unwrap().conditions.len(), 1);
        assert!(!d.remove_condition(si, 0));
    }
}
