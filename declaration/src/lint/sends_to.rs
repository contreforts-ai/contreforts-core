//! `contreforts:sendsTo` (contreforts/contreforts-config#28): every object of the term is the
//! `sh:path` IRI of a property shape on the same node shape.
//!
//! The write path compares the bound fields of a patch against the stored connector by field
//! id. A binding to a field of another connector, to a field nobody declares, or to a literal,
//! names nothing it can compare, so the secret would follow a changed destination unchecked.
//! The rule is about the *other* property shapes of the node shape, which no SHACL constraint can
//! see, so it is a lint, like [`super::config_field`]. That the term sits only on a secret is
//! meta-shape META-7.

use oxigraph::model::{Graph, NamedNodeRef, TermRef};
use shacl_rust::Shape;
use shacl_rust::core::path::PathElement;

use crate::error::Violation;

pub(crate) const SENDS_TO_PREDICATE: NamedNodeRef<'static> =
    NamedNodeRef::new_unchecked("https://contreforts.ds-labs.org/ontologies/declaration#sendsTo");

fn path_iri(shape: &Shape<'_>) -> Option<String> {
    match shape.path.as_ref()?.get_elements() {
        [PathElement::Iri(iri)] => Some(iri.as_str().to_string()),
        _ => None,
    }
}

/// One violation per `contreforts:sendsTo` object, on any node shape's direct `sh:property`
/// children, that is not the simple `sh:path` IRI of a sibling property shape.
pub(crate) fn check(shapes: &[Shape<'_>], graph: &Graph) -> Vec<Violation> {
    let mut violations = Vec::new();
    for shape in shapes {
        let siblings: Vec<String> = shape.property_shapes.iter().filter_map(path_iri).collect();
        for prop in &shape.property_shapes {
            for object in graph.objects_for_subject_predicate(prop.node, SENDS_TO_PREDICATE) {
                if let TermRef::NamedNode(n) = object
                    && siblings.iter().any(|s| s == n.as_str())
                {
                    continue;
                }
                violations.push(Violation::sends_to(
                    Some(prop.get_name()),
                    format!(
                        "property shape \"{}\" on node shape \"{}\" declares contreforts:sendsTo \
                         {object}, which is not the sh:path of a property on the same node shape. \
                         Name the field that says where this secret is sent, by its sh:path IRI.",
                        prop.get_name(),
                        shape.get_name(),
                    ),
                ));
            }
        }
    }
    violations
}
