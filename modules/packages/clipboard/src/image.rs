//! `writeImage` names a picture by its address, so its bytes never pass through the app's state.
use super::*;

pub(super) fn write() -> OperationDecl {
    OperationDecl {
        name: WRITE_IMAGE.into(),
        slice: IMAGE.into(),
        affinity: ExecutionAffinity::Pool,
        sync_from_owner: false,
        args: vec![FieldDecl {
            name: "source".into(),
            ty: TypeRef::String { max_bytes: None },
            optional: false,
            doc: "The address of a picture of the app.".into(),
        }],
        result: TypeRef::Unit,
        errors: WRITE_IMAGE_ERRORS.map(String::from).into(),
        resources: vec![ResourceKey::new(PACKAGE_ID, "pasteboard")],
        coordinators: vec![],
        contention: ContentionPolicy::Queue,
        retain_lease_across_callbacks: false,
        callbacks: vec![],
        durable: None,
        grants: vec![GrantSpec::Capability {
            name: "clipboard.write".into(),
        }],
        read_only: false,
        requires_user_activation: false,
        requires_foreground: true,
        doc: "Copy a picture as a PNG without its metadata.".into(),
    }
}

pub(super) fn shape() -> ShapeDecl {
    let string = TypeRef::String { max_bytes: None };
    let pixels = TypeRef::Float {
        min: None,
        max: None,
    };
    ShapeDecl {
        name: "ClipboardImage".into(),
        fields: [
            ("path", string.clone(), "Temporary app file."),
            ("type", string, "MIME type of the file."),
            ("width", pixels.clone(), "Width in pixels."),
            ("height", pixels, "Height in pixels."),
        ]
        .into_iter()
        .map(|(name, inner, doc)| FieldDecl {
            name: name.into(),
            ty: TypeRef::Option {
                inner: Box::new(inner),
            },
            optional: false,
            doc: doc.into(),
        })
        .collect(),
        doc: "All fields are empty when the clipboard has no picture.".into(),
    }
}

pub(super) fn read() -> OperationDecl {
    OperationDecl {
        name: READ_IMAGE.into(),
        slice: PASTE.into(),
        args: vec![],
        result: TypeRef::Named {
            name: "ClipboardImage".into(),
        },
        errors: vec![
            "PermissionDenied".into(),
            "UNAVAILABLE".into(),
            "INVALID_IMAGE".into(),
            "PAYLOAD_TOO_LARGE".into(),
            "SAVE_FAILED".into(),
        ],
        grants: vec![GrantSpec::Capability {
            name: "clipboard.read".into(),
        }],
        requires_user_activation: true,
        doc: "Paste a sanitized PNG into a temporary file.".into(),
        ..write()
    }
}
