// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! The shells and the solids of a model, and the representation that lists the solids.
//!
//! They come after every face: the faces of each shell are numbers the face loop collected.

use std::io::{self, Write};

use super::sink::{Id, Sink};
use crate::brep::Brep;
use crate::nesting::Role;

/// The number of the entity that lists the solids: it is in the product part, with its number
/// fixed, and is written last because it has to name them.
const REPRESENTATION: Id = 10;
/// The placement of the model in the product part: the origin and the axes.
const PLACEMENT: Id = 11;
/// The context of the representation: the units and the uncertainty.
const CONTEXT: Id = 16;

fn closed_shell<W: Write>(sink: &mut Sink<W>, faces: &[Id]) -> io::Result<Id> {
    sink.entity("CLOSED_SHELL", |a| {
        a.label();
        a.references(faces.iter().copied());
    })
}

/// The solids of the model, in the order of their outer shells: each is its outer shell and the
/// shells of its cavities, and then the solid itself (`MANIFOLD_SOLID_BREP`, or `BREP_WITH_VOIDS`
/// with cavities). The shell of a cavity is written like the shell of any solid, its faces facing
/// away from the space it encloses (into the material: the B-rep has them so), and the oriented
/// shell turns it the other way with `.F.`, which is what the standard asks of a void
/// (ISO 10303-42: every `orientation` of `brep_with_voids.voids` is false) and what
/// OpenCASCADE's own writer does. Returns the number of every solid.
pub(super) fn write_solids<W: Write>(
    sink: &mut Sink<W>,
    brep: &Brep,
    name: &str,
    faces_of_shell: &[Vec<Id>],
) -> io::Result<Vec<Id>> {
    let mut voids_of: Vec<Vec<usize>> = vec![Vec::new(); brep.shells];
    for (shell, role) in brep.roles.iter().enumerate() {
        if let Role::Void { of } = role {
            voids_of[*of as usize].push(shell);
        }
    }
    let mut solids = Vec::new();
    for (shell, role) in brep.roles.iter().enumerate() {
        if *role != Role::Solid {
            continue;
        }
        let outer = closed_shell(sink, &faces_of_shell[shell])?;
        let mut oriented = Vec::with_capacity(voids_of[shell].len());
        for &cavity in &voids_of[shell] {
            let closed = closed_shell(sink, &faces_of_shell[cavity])?;
            oriented.push(sink.entity("ORIENTED_CLOSED_SHELL", |a| {
                a.label();
                a.raw("*");
                a.reference(closed);
                a.flag(false);
            })?);
        }
        solids.push(if oriented.is_empty() {
            sink.entity("MANIFOLD_SOLID_BREP", |a| {
                a.text(name);
                a.reference(outer);
            })?
        } else {
            sink.entity("BREP_WITH_VOIDS", |a| {
                a.text(name);
                a.reference(outer);
                a.references(oriented.iter().copied());
            })?
        });
    }
    Ok(solids)
}

/// `#10`: the shape of the part, its placement, the solids and the context.
pub(super) fn write_representation<W: Write>(sink: &mut Sink<W>, solids: &[Id]) -> io::Result<()> {
    sink.entity_numbered(REPRESENTATION, "ADVANCED_BREP_SHAPE_REPRESENTATION", |a| {
        a.label();
        a.list(|items| {
            items.reference(PLACEMENT);
            for solid in solids {
                items.reference(*solid);
            }
        });
        a.reference(CONTEXT);
    })
}
