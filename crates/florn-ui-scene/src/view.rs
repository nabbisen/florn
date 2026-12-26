//! The canvas's scene for a scenario's workspace (RFC 014 rule 15, item 2): the topology for the
//! network, the schematic for the circuit. The schematic's layout is computed once for a scenario
//! and kept here, keyed by the scenario's hash; everything else is the scene built per frame.
use florn_ui_model::topology::Point;
use florn_ui_model::workspace::SceneKind;
use florn_ui_model::{Selection, ViewModel};

use crate::schematic::{self, Schematic};
use crate::{Description, Scene};

/// What the canvas draws and the layout it keeps.
#[derive(Default)]
pub struct View {
    layout: Option<(String, Schematic)>,
}

impl View {
    /// The scene the canvas shows now, at `instant`.
    pub fn scene(&mut self, vm: &ViewModel, instant: u64) -> Scene {
        match vm.workspace.scene() {
            SceneKind::Schematic => match self.schematic(vm) {
                Some(l) => schematic::build(vm, l),
                None => Scene::default(),
            },
            SceneKind::Topology => crate::build(vm, instant),
            SceneKind::Market => crate::candles::market(vm),
        }
    }

    /// Show the whole of what the canvas draws.
    pub fn fit(&mut self, vm: &mut ViewModel) {
        match vm.workspace.scene() {
            SceneKind::Schematic => {
                if let Some(l) = self.schematic(vm).cloned() {
                    schematic::fit(vm, &l);
                }
            }
            SceneKind::Topology => crate::fit_all(vm),
            // The chart's window is the plots': where it follows, it is set for the size it has.
            SceneKind::Market => vm.refollow(),
        }
    }

    /// What is under a screen point.
    pub fn hit_test(&mut self, vm: &ViewModel, screen: Point, radius_px: f32) -> Selection {
        match vm.workspace.scene() {
            SceneKind::Schematic => match self.schematic(vm) {
                Some(l) => schematic::hit_test(vm, l, screen, radius_px),
                None => Selection::None,
            },
            SceneKind::Topology => crate::hit_test(vm, screen, radius_px),
            // The chart's pointer is the cursor (PR-72); no element is selected from it.
            SceneKind::Market => Selection::None,
        }
    }

    /// What the scene shows, in counts, for the canvas's description.
    pub fn description(&mut self, vm: &ViewModel) -> Description {
        self.scene(vm, vm.topology.instant).description
    }

    /// The schematic's layout of the scenario that is loaded, computed once for it.
    pub fn schematic(&mut self, vm: &ViewModel) -> Option<&Schematic> {
        let s = vm.scenario.as_ref()?;
        if self.layout.as_ref().is_none_or(|(sha, _)| *sha != s.sha256) {
            self.layout = Some((s.sha256.clone(), Schematic::of(s)));
        }
        self.layout.as_ref().map(|(_, l)| l)
    }

    /// The digest of the layout in view, for the journeys to compare with the native one.
    pub fn digest(&mut self, vm: &ViewModel) -> Option<u64> {
        self.schematic(vm).map(Schematic::digest)
    }
}
