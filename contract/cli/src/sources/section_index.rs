//! LLP 1084. Project the sections before windowing. The rail uses the same
//! keys as the list, including the ones without a mounted view.
use contract_syntax::{
    Action, Attr, BinOp, Component, Expr, File, Node, Param, Span, Stmt, StyleDecl, SyntaxError,
    TemplatePart, TypeExpr, VisitSpans,
};

pub(super) fn expand(file: &mut File, target: Option<&str>) -> Result<(), SyntaxError> {
    if !file
        .components
        .iter()
        .any(|c| index_attr(&c.view).is_some())
    {
        return Ok(());
    }
    let ios = matches!(target, None | Some("ios"));
    if ios {
        file.element_paths(indexed_list);
    }
    let mut rails = Rails {
        ios,
        styles: &file.styles,
        components: Vec::new(),
    };
    for component in &mut file.components {
        if index_attr(&component.view).is_none() {
            continue;
        }
        let view = &mut component.view;
        let single = view.len() == 1;
        let needs_panel = rails.visit(view, &mut component.actions)?;
        if let Some(a) = index_attr(view) {
            let fix = if a.name == "searchSectionIndex" {
                "Put `searchSectionIndex` on the list that contains the indexed sections."
            } else {
                "Put `sectionIndexLabel` on a direct section of a grouped list or on the section in its single keyed loop. Filter the groups before the loop."
            };
            return Err(refuse(a.span, fix));
        }
        if single && needs_panel {
            rails.panel(view)?;
        }
    }
    file.components.extend(rails.components);
    Ok(())
}

fn indexed_list(node: &Node) -> bool {
    let Node::Element { tag, children, .. } = node else {
        return false;
    };
    let sections = match children.as_slice() {
        [Node::Each { body, .. }] => body.as_slice(),
        nodes => nodes,
    };
    tag == "list"
        && sections.iter().any(|n| {
            matches!(n, Node::Element { tag, attrs, .. }
        if tag == "section" && attrs.iter().any(|a| a.name == "sectionIndexLabel"))
        })
}

fn index_attr(nodes: &[Node]) -> Option<&Attr> {
    Node::walk_once(nodes).find_map(|node| match node {
        Node::Element { attrs, .. } => attrs
            .iter()
            .find(|a| matches!(a.name.as_str(), "sectionIndexLabel" | "searchSectionIndex")),
        _ => None,
    })
}

fn refuse(span: Span, message: &str) -> SyntaxError {
    SyntaxError {
        id: "lower-grouped-list",
        message: message.into(),
        span,
    }
}

fn attr(name: &str, value: Expr) -> Attr {
    Attr {
        name: name.into(),
        span: value.span(),
        value,
        written: false,
    }
}

struct Rails<'a> {
    ios: bool,
    styles: &'a [StyleDecl],
    components: Vec<Component>,
}

impl Rails<'_> {
    // A component root or a loop needs a separate panel for each list.
    // The panel takes the list's place in the outer flex layout.
    fn panel(&self, view: &mut Vec<Node>) -> Result<(), SyntaxError> {
        if let [Node::Let { body, .. }] = view.as_mut_slice() {
            return self.panel(body);
        }
        let span = view[0].span();
        let mut panel = Vec::new();
        if let [Node::Element { tag, attrs, .. }, Node::Use { .. }] = view.as_mut_slice() {
            if tag == "list" {
                let rows = self.rows(attrs)?;
                if rows.iter().any(outer) {
                    take(attrs, "class");
                    attrs.extend(rows);
                }
                panel.extend(attrs.extract_if(.., |a| outer(a)));
                if !panel.iter().any(|a| a.name == "min-height") {
                    panel.push(attr("min-height", Expr::Number(0., span)));
                }
                attrs.push(attr("flex", Expr::Number(1., span)));
            }
        }
        self.anchor(&mut panel, span)?;
        *view = vec![Node::Element {
            tag: "column".into(),
            positional: Vec::new(),
            attrs: panel,
            span,
            instance: 0,
            children: std::mem::take(view).into(),
        }];
        Ok(())
    }

    // A branch has no box. Carry the rail up to the first element that can
    // contain it, leaving a route's scroller directly below its header.
    fn visit(
        &mut self,
        nodes: &mut Vec<Node>,
        actions: &mut Vec<Action>,
    ) -> Result<bool, SyntaxError> {
        let mut needs_panel = false;
        let mut i = 0;
        while i < nodes.len() {
            let node = &mut nodes[i];
            let mut inside = false;
            for (children, _) in node.scoped_child_lists_mut() {
                inside |= self.visit(children, actions)?;
            }
            i += 1;
            if let Node::Each { body, .. } = node {
                if inside {
                    self.panel(body)?;
                }
                continue;
            }
            let Node::Element {
                tag,
                attrs,
                children,
                span,
                ..
            } = node
            else {
                needs_panel |= inside;
                continue;
            };
            if inside {
                self.anchor(attrs, *span)?;
            }
            if tag == "list" {
                if let Some(rail) = self.list(attrs, children, *span, actions)? {
                    nodes.insert(i, rail);
                    needs_panel |= self.ios;
                    i += 1;
                }
            }
        }
        Ok(needs_panel)
    }

    fn list(
        &mut self,
        attrs: &mut Vec<Attr>,
        children: &mut [Node],
        span: Span,
        actions: &mut Vec<Action>,
    ) -> Result<Option<Node>, SyntaxError> {
        let windowed = attrs
            .iter()
            .any(|a| a.name == "virtualized" && matches!(a.value, Expr::Bool(true, _)));
        let serial = self.components.len();
        let prefix = take(attrs, contract_syntax::LOCAL_ID_PATH).unwrap_or(Expr::None(span));
        let search = take(attrs, "searchSectionIndex");
        let Some((labels, keys)) = entries(children, &prefix, span, self.ios, windowed)? else {
            if let Some(search) = search {
                return Err(refuse(search.span(), "`searchSectionIndex` needs a direct section with `sectionIndexLabel` or a single keyed loop of indexed sections. Put the search field in the first one."));
            }
            return Ok(None);
        };
        self.check_list(attrs, span)?;
        let mut args = vec![
            attr("sectionIndexLabel", labels),
            attr(
                "searchSectionIndex",
                search.unwrap_or(Expr::Bool(false, span)),
            ),
        ];
        // A typed use keeps view locals and the state of each repeated rail
        // in their own scope. An empty body checks the same inputs on other hosts.
        let template = include_str!("section_index.contract");
        let mut rail = contract_syntax::parse(template)?.components.remove(0);
        rail.visit_spans(&mut |s| *s = span);
        if !self.ios {
            rail = Component {
                props: rail
                    .props
                    .into_iter()
                    .filter(|p| args.iter().any(|a| a.name == p.name))
                    .collect(),
                view: vec![Node::Empty(span)],
                span,
                ..Default::default()
            };
        } else {
            let id = if windowed {
                identity(attrs, prefix)
            } else {
                Expr::Str(String::new(), span)
            };
            // Bind the keys here. Their type is inferred from the loop, so a
            // numeric key reaches the window without a conversion to text.
            let name = format!("sectionJump${serial}");
            actions.push(reveal(name.clone(), windowed, span));
            args.push(attr("jump", Expr::Call(name, vec![id, keys].into(), span)));
            if let Some(test) = attrs.iter().find(|a| a.name == "testId") {
                args.push(attr("identifier", test.value.clone()));
            } else {
                rail.props.retain(|p| p.name != "identifier");
                if let Node::Element { attrs, .. } = &mut rail.view[0] {
                    take(attrs, "testId");
                }
            }
        }
        rail.name = format!("SectionIndex${serial}");
        let call = Node::Use {
            name: rail.name.clone(),
            args,
            children: Default::default(),
            span,
        };
        self.components.push(rail);
        Ok(Some(call))
    }

    fn anchor(&self, attrs: &mut Vec<Attr>, span: Span) -> Result<(), SyntaxError> {
        let class = self.rows(attrs)?;
        let mut position = attrs
            .iter()
            .chain(&class)
            .find(|a| a.name == "position")
            .map(|a| a.value.clone())
            .unwrap_or(Expr::None(span));
        if contain(&mut position) {
            take(attrs, "position");
            attrs.push(attr("position", position));
        }
        Ok(())
    }

    fn rows(&self, attrs: &[Attr]) -> Result<Vec<Attr>, SyntaxError> {
        let style = |name: &str| {
            self.styles
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.attrs.as_slice())
        };
        contract_lower::style_class_rows(attrs, &style, &[])
            .map(|v| v.map(|(_, rows)| rows).unwrap_or_default())
            .map_err(|e| SyntaxError {
                id: e.id,
                span: e.span,
                message: e.message,
            })
    }

    fn check_list(&self, attrs: &mut Vec<Attr>, span: Span) -> Result<(), SyntaxError> {
        let rows = self.rows(attrs)?;
        let all = || attrs.iter().chain(&rows);
        if !all()
            .find(|a| a.name == "listStyle")
            .is_some_and(|a| matches!(&a.value, Expr::Str(s, _) if s != "none"))
        {
            return Err(refuse(span, "`sectionIndexLabel` needs a grouped list. Set `listStyle` to `plain`, `grouped` or `inset-grouped`."));
        }
        if let Some(a) = all().find(|a| {
            matches!(
                a.name.as_str(),
                "margin-right" | "margin-left" | "margin" | "margin-inline"
            )
        }) {
            return Err(refuse(a.span, "Use `margin-inline-end` in points for extra space beside the section index and `margin-inline-start` for the opposite side."));
        }
        let margin = all().find(|a| a.name == "margin-inline-end");
        let mut space = Expr::Number(24., span);
        if let Some(m) = margin {
            let mut extra = m.value.clone();
            points(&mut extra, self.ios)?;
            if !self.ios {
                if extra != m.value {
                    take(attrs, "margin-inline-end");
                    attrs.push(attr("margin-inline-end", extra));
                }
                return Ok(());
            }
            space = Expr::Binary(BinOp::Add, Box::new(extra), Box::new(space), m.span);
        }
        if self.ios {
            take(attrs, "margin-inline-end");
            attrs.push(attr("margin-inline-end", space));
        }
        Ok(())
    }
}

// A missing class arm uses the ordinary default before adding index space.
fn points(value: &mut Expr, ios: bool) -> Result<(), SyntaxError> {
    match value {
        Expr::Ternary(_, yes, no, _) => {
            points(yes, ios)?;
            points(no, ios)?;
        }
        Expr::None(span) => {
            if ios {
                *value = Expr::Number(0., *span);
            }
        }
        Expr::Number(n, _) if *n >= 0. => {}
        Expr::Str(..) | Expr::Template(..) | Expr::Bool(..) | Expr::Number(..) => {
            return Err(refuse(value.span(), "Give `margin-inline-end` a nonnegative number of points beside the section index, for example `margin-inline-end=8`."));
        }
        _ => {
            let at = value.span();
            let ty = TypeExpr::Named("number".into(), at);
            let input = Expr::Typed(Box::new(value.clone()), ty, at);
            *value = if ios {
                Expr::Call("max".into(), vec![Expr::Number(0., at), input].into(), at)
            } else {
                input
            };
        }
    }
    Ok(())
}

fn outer(a: &Attr) -> bool {
    let name = a.name.as_str();
    matches!(
        name,
        "flex"
            | "flex-grow"
            | "flex-shrink"
            | "flex-basis"
            | "align-self"
            | "height"
            | "min-height"
            | "max-height"
            | "width"
            | "min-width"
            | "max-width"
            | "navigationKey"
            | "position"
            | "top"
            | "right"
            | "bottom"
            | "left"
            | "inset"
    ) || name.starts_with("inset-")
}

fn contain(value: &mut Expr) -> bool {
    match value {
        Expr::Ternary(_, yes, no, _) => return contain(yes) | contain(no),
        Expr::None(_) => {}
        Expr::Str(s, _) if s == "static" => {}
        _ => return false,
    }
    *value = Expr::Str("relative".into(), value.span());
    true
}

fn reveal(name: String, windowed: bool, span: Span) -> Action {
    let var = |name: &str| Expr::Ident(name.into(), span);
    let param = |name: &str, ty: Option<&str>| Param {
        name: name.into(),
        ty: ty.map(|t| TypeExpr::Named(t.into(), span)),
        span,
    };
    let option = |name: &str, v: &str| {
        Expr::NamedArg(name.into(), Box::new(Expr::Str(v.into(), span)), span)
    };
    let mut args = Vec::new();
    if windowed {
        args.push(var("listId"));
    }
    args.extend([
        var("k"),
        option("block", "start"),
        option("behavior", "instant"),
    ]);
    let scroll = Stmt::Command {
        name: "scrollIntoView".into(),
        args,
        span,
    };
    Action {
        name,
        span,
        params: vec![
            param("listId", Some("string")),
            param("keys", None),
            param("n", Some("number")),
        ],
        requires: Vec::new(),
        body: vec![Stmt::Match {
            subject: Expr::Call("at".into(), vec![var("keys"), var("n")].into(), span),
            some: ("k".into(), vec![scroll]),
            none: Vec::new(),
            span,
        }],
    }
}

fn take(attrs: &mut Vec<Attr>, name: &str) -> Option<Expr> {
    let index = attrs.iter().position(|a| a.name == name)?;
    Some(attrs.remove(index).value)
}

fn identity(attrs: &mut Vec<Attr>, value: Expr) -> Expr {
    if let Some(a) = attrs.iter().find(|a| a.name == "id") {
        return a.value.clone();
    }
    attrs.push(attr("id", value.clone()));
    value
}

fn label(node: &mut Node) -> Option<(Expr, &mut Vec<Attr>)> {
    let Node::Element { tag, attrs, .. } = node else {
        return None;
    };
    if tag != "section" {
        return None;
    }
    Some((take(attrs, "sectionIndexLabel")?, attrs))
}

fn entries(
    nodes: &mut [Node],
    prefix: &Expr,
    span: Span,
    ios: bool,
    windowed: bool,
) -> Result<Option<(Expr, Expr)>, SyntaxError> {
    if let [Node::Each {
        var,
        index,
        list,
        key,
        body,
        ..
    }] = nodes
    {
        let [section] = body.as_mut_slice() else {
            return Ok(None);
        };
        let Some((title, attrs)) = label(section) else {
            return Ok(None);
        };
        let map = |expr| {
            let params = std::iter::once(var.clone()).chain(index.clone()).collect();
            let arrow = Expr::Arrow {
                params,
                body: Box::new(expr),
                span,
            };
            Expr::Call("map".into(), vec![list.clone(), arrow].into(), span)
        };
        let key = if ios && !windowed {
            let parts = vec![
                TemplatePart::Expr(prefix.clone()),
                TemplatePart::Text("-".into()),
                TemplatePart::Expr(key.clone()),
            ];
            identity(attrs, Expr::Template(parts, span))
        } else {
            key.clone()
        };
        return Ok(Some((map(title), map(key))));
    }
    let mut seen = std::collections::HashSet::new();
    let mut labels = Vec::new();
    let mut keys = Vec::new();
    for (i, node) in nodes.iter_mut().enumerate() {
        if let Some((title, attrs)) = label(node) {
            if let Expr::Str(label, at) = &title {
                if !seen.insert(label.clone()) {
                    return Err(refuse(
                        *at,
                        "Give each indexed section a different `sectionIndexLabel`.",
                    ));
                }
            }
            labels.push(title);
            if ios {
                let parts = vec![
                    TemplatePart::Expr(prefix.clone()),
                    TemplatePart::Text(format!("-{i}")),
                ];
                keys.push(identity(attrs, Expr::Template(parts, span)));
            }
        }
    }
    Ok((!labels.is_empty()).then(|| {
        (
            Expr::List(labels.into(), span),
            Expr::List(keys.into(), span),
        )
    }))
}
