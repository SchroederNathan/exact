#include "Session.h"
#include "Clock.h"
#include <stdlib.h>
#include <string.h>

#define MAX_NODES 64

typedef struct {
    int present;
    ExactSceneNode node;
    int64_t parent;
    uint32_t children[8];
    size_t children_count;
    char text[128];
    uint32_t role;
    bool inert;
    bool has_href;
    bool has_gesture;
} FakeNode;

typedef struct {
    ExactSceneHeader header;
    FakeNode nodes[MAX_NODES];
    uint32_t order[MAX_NODES];
    size_t order_count;
    ExactSceneNode touched_nodes[MAX_NODES];
    size_t touched_count;
    uint32_t child_array;
    uint32_t revision_children[10];
    size_t revision_child_count;
    uint32_t moved;
    int64_t destination;
    ExactScenePaintOrder stacking;
    uint32_t stacking_array;
    uint32_t stacking_table;
    uint32_t press_calls;
    uint32_t last_pressed_node;
    uint64_t change_revision;
    uint32_t changes;
    double latest;
    uint32_t scroll_ends;
    uint32_t renewed;
    double scroll_offset;
    double resting_offset;
    uint32_t ack_calls;
    uint64_t last_ack_revision;
    uint32_t dummy_side_row;
    int pending_revision;
} FakeScene;

static FakeScene g_scene;

void test_scene_reset(void) {
    memset(&g_scene, 0, sizeof(g_scene));
    g_scene.header.session = 1;
    g_scene.header.revision = 0;
    g_scene.header.whole = 1;
    g_scene.header.roots = 1;
    g_scene.dummy_side_row = 1;
    for (int i = 0; i < MAX_NODES; ++i) {
        g_scene.nodes[i].parent = -1;
    }
}

void test_scene_set_node(
    uint32_t id, uint32_t gen, uint32_t kind, uint32_t flags,
    float x, float y, float w, float h,
    int64_t parent, uint32_t role, const char *text
) {
    if (id >= MAX_NODES) return;
    FakeNode *fn = &g_scene.nodes[id];
    int was_present = fn->present;
    fn->present = 1;
    fn->node.node = id;
    fn->node.generation = gen;
    fn->node.kind = kind;
    fn->node.flags = flags;
    fn->node.x = x;
    fn->node.y = y;
    fn->node.width = w;
    fn->node.height = h;
    fn->parent = parent;
    fn->role = role;
    fn->inert = false;
    if (text) {
        strncpy(fn->text, text, sizeof(fn->text) - 1);
        fn->text[sizeof(fn->text) - 1] = '\0';
    } else {
        fn->text[0] = '\0';
    }
    if (!was_present) {
        g_scene.order[g_scene.order_count++] = id;
        if (parent >= 0 && parent < MAX_NODES) {
            FakeNode *p = &g_scene.nodes[parent];
            if (p->children_count < 8) {
                p->children[p->children_count++] = id;
            }
        }
    }
}

static void omit_node(uint32_t *ids, size_t *count, uint32_t id) {
    for (size_t i = 0; i < *count; ++i) {
        if (ids[i] != id) continue;
        memmove(ids + i, ids + i + 1, (*count - i - 1) * sizeof(*ids));
        --*count;
        return;
    }
    abort();
}

void test_scene_move(uint32_t id, int64_t parent) {
    if (id >= MAX_NODES || parent < -1 || parent >= MAX_NODES) abort();
    FakeNode *child = &g_scene.nodes[id];
    if (!child->present || child->parent >= MAX_NODES) abort();
    if (child->parent >= 0) {
        FakeNode *from = &g_scene.nodes[child->parent];
        omit_node(from->children, &from->children_count, id);
    }
    child->parent = parent;
    if (parent >= 0) {
        FakeNode *to = &g_scene.nodes[parent];
        if (!to->present || to->children_count >= 8) abort();
        to->children[to->children_count++] = id;
    }
}

void test_scene_remove_leaf(uint32_t id) {
    if (id >= MAX_NODES || !g_scene.nodes[id].present || g_scene.nodes[id].children_count) abort();
    int64_t parent = g_scene.nodes[id].parent;
    if (parent < 0 || parent >= MAX_NODES) abort();
    FakeNode *p = &g_scene.nodes[parent];
    omit_node(p->children, &p->children_count, id);
    omit_node(g_scene.order, &g_scene.order_count, id);
    g_scene.nodes[id].present = 0;
}

void test_scene_set_inert(uint32_t id, bool inert) {
    if (id < MAX_NODES) g_scene.nodes[id].inert = inert;
}

void test_scene_set_side_flags(uint32_t id, bool has_href, bool has_gesture) {
    if (id >= MAX_NODES) return;
    g_scene.nodes[id].has_href = has_href;
    g_scene.nodes[id].has_gesture = has_gesture;
}

void test_scene_commit_revision(uint64_t revision, uint32_t whole, const uint32_t *touched, size_t touched_count) {
    g_scene.header.base = g_scene.header.revision;
    g_scene.header.revision = revision;
    g_scene.header.whole = whole;
    g_scene.touched_count = 0;
    for (size_t i = 0; i < touched_count && i < MAX_NODES; ++i) {
        uint32_t id = touched[i];
        if (id < MAX_NODES && g_scene.nodes[id].present) {
            g_scene.touched_nodes[g_scene.touched_count++] = g_scene.nodes[id].node;
        }
    }
    g_scene.pending_revision = 1;
}

// Move a node between a parent and the roots. The snapshot keeps the old
// links until the revision is applied.
void test_scene_reparent(uint32_t id, int64_t destination, uint32_t array) {
    if (id >= MAX_NODES || !g_scene.nodes[id].present) abort();
    bool promote = destination < 0;
    if (promote == (g_scene.nodes[id].parent < 0)) abort();
    uint32_t parent = promote ? g_scene.nodes[id].parent : destination;
    if (parent >= MAX_NODES || !g_scene.nodes[parent].present) abort();
    test_scene_commit_revision(g_scene.header.revision + 1, 0, &parent, 1);
    g_scene.moved = id;
    g_scene.destination = destination;
    g_scene.child_array = array;
    g_scene.header.roots = promote ? 2 : 1;
    g_scene.revision_children[0] = 1;
    g_scene.revision_children[1] = id;
    g_scene.revision_child_count = g_scene.header.roots;
    FakeNode *p = &g_scene.nodes[parent];
    for (size_t i = 0; i < p->children_count; ++i) {
        if (p->children[i] != id) g_scene.revision_children[g_scene.revision_child_count++] = p->children[i];
    }
    if (!promote) g_scene.revision_children[g_scene.revision_child_count++] = id;
    g_scene.touched_nodes[0].children_offset = g_scene.header.roots;
    g_scene.touched_nodes[0].children_count = g_scene.revision_child_count - g_scene.header.roots;
}

uint32_t test_scene_ack_calls(void) { return g_scene.ack_calls; }
uint64_t test_scene_last_ack_revision(void) { return g_scene.last_ack_revision; }

void test_scene_stack(uint32_t array, uint32_t table, uint32_t node, int64_t rank) {
    g_scene.stacking_array = array;
    g_scene.stacking_table = table;
    g_scene.stacking = (ExactScenePaintOrder){ .node = node, .rank = rank };
    g_scene.header.tables = 1ULL << table;
}
uint32_t test_scene_press_calls(void) { return g_scene.press_calls; }
uint32_t test_scene_last_pressed_node(void) { return g_scene.last_pressed_node; }

void *exact_session_create(const uint8_t *p, size_t n, uint64_t id, float w, float h, float f, ExactMeasure m, void *c) {
    (void)p; (void)n; (void)id; (void)w; (void)h; (void)f; (void)m; (void)c;
    return &g_scene;
}
bool exact_session_open(void *s, const uint8_t *u, size_t n) { (void)s; (void)u; (void)n; return true; }
bool exact_session_resize(void *s, float w, float h, float f) { (void)s; (void)w; (void)h; (void)f; return true; }
const uint8_t *exact_session_error(void *s, size_t *n) { (void)s; *n = 0; return (const uint8_t *)""; }
void *exact_session_take(void *s) {
    (void)s;
    if (!g_scene.pending_revision) return NULL;
    g_scene.pending_revision = 0;
    return &g_scene;
}
void exact_session_free(void *s) { (void)s; }
const ExactSceneHeader *exact_revision_header(const void *r) { (void)r; return &g_scene.header; }
const void *exact_revision_rows(const void *r, uint32_t array, size_t *count) {
    (void)r;
    // SceneArray.node == 0
    if (array == 0) {
        *count = g_scene.touched_count;
        return g_scene.touched_nodes;
    }
    if (g_scene.stacking.node && array == g_scene.stacking_array) {
        *count = 1;
        return &g_scene.stacking;
    }
    if (g_scene.revision_child_count && array == g_scene.child_array) {
        *count = g_scene.revision_child_count;
        return g_scene.revision_children;
    }
    *count = 0;
    return NULL;
}
void exact_revision_release(void *r) { (void)r; }
bool exact_session_press(void *s, const ExactSceneTarget *t) {
    (void)s;
    g_scene.press_calls += 1;
    if (t) g_scene.last_pressed_node = t->node;
    return true;
}
bool exact_session_text(void *s, const ExactSceneTarget *t, const uint8_t *b, size_t n) { (void)s; (void)t; (void)b; (void)n; return true; }
bool exact_session_back(void *s) { (void)s; return true; }
bool exact_session_dismiss_modal(void *s, uint64_t o, uint32_t m) { (void)s; (void)o; (void)m; return true; }
bool exact_session_run(void *s) { (void)s; return true; }
bool exact_session_acknowledge(void *s, const ExactSceneAcknowledgement *ack) {
    (void)s;
    g_scene.ack_calls += 1;
    if (ack) g_scene.last_ack_revision = ack->revision;
    return true;
}
bool exact_session_refuse(void *s, const ExactSceneAcknowledgement *ack) { (void)s; (void)ack; return true; }
void exact_session_keep_turns(void *s) { (void)s; }
uint64_t test_change_revision(void) { return g_scene.change_revision; }
uint32_t test_changes(void) { return g_scene.changes; }
double test_latest(void) { return g_scene.latest; }
uint32_t test_scroll_ends(void) { return g_scene.scroll_ends; }
double test_scroll_offset(void) { return g_scene.scroll_offset; }
double test_resting_offset(void) { return g_scene.resting_offset; }
bool exact_session_scrolled(void *s, uint64_t id, uint32_t g, const ExactSceneTarget *t, double o, double maximum, bool completed) {
    (void)s; (void)id; (void)g;
    if (t->node == 3) {
        g_scene.change_revision = t->revision;
        g_scene.changes++;
        g_scene.latest = o;
    }
    if (t->node == 2) {
        g_scene.scroll_offset = o;
        if (completed) {
            g_scene.resting_offset = o;
            g_scene.scroll_ends++;
        }
    }
    return true;
}
bool exact_session_scroll_quiet(void *s, uint32_t n, double *o, double *v) { (void)s; (void)n; (void)o; (void)v; return false; }
void exact_session_scroll_interactive(void *s, bool a) { (void)s; (void)a; }
void test_renew_scroll(void) { g_scene.renewed = 2; }
void exact_session_take_renewed(void *s, void *ctx, void (*cb)(void *, uint32_t)) {
    (void)s;
    if (g_scene.renewed) cb(ctx, g_scene.renewed);
    g_scene.renewed = 0;
}
bool exact_session_live_clock(void *s, ExactNow n) { (void)s; (void)n; return true; }
bool exact_session_deadline(void *s, double a, double *b, double *c) { (void)s; (void)a; (void)b; (void)c; return false; }
bool exact_session_wake(void *s, double a) { (void)s; (void)a; return true; }
double exact_clock_now(void) { return 0.0; }

void *exact_snapshot_create(void) { return &g_scene; }
bool exact_snapshot_admits_canvas(void) { return false; }
bool exact_snapshot_apply(void *s, const void *r) {
    if (g_scene.moved) {
        test_scene_move(g_scene.moved, g_scene.destination);
        g_scene.moved = 0;
    }
    return true;
}
// The fixture uses integral point coordinates and has no grid-dependent siblings.
const uint32_t *exact_snapshot_grid_update(
    void *s, const void *r, double scale, const uint32_t *dirty, size_t len, size_t *count
) {
    *count = 0;
    return NULL;
}
ExactPixelRect exact_snapshot_pixel_rect(const void *s, int64_t parent, ExactPixelRect rect) {
    return rect;
}
const ExactSceneHeader *exact_snapshot_header(const void *s) { (void)s; return &g_scene.header; }
const ExactSceneNode *exact_snapshot_node(const void *s, uint32_t id) {
    (void)s;
    if (id >= MAX_NODES || !g_scene.nodes[id].present) return NULL;
    return &g_scene.nodes[id].node;
}
int64_t exact_snapshot_parent(const void *s, uint32_t id) {
    (void)s;
    if (id >= MAX_NODES || !g_scene.nodes[id].present) return -1;
    return g_scene.nodes[id].parent;
}
const ExactSceneFont *exact_snapshot_font(const void *s, uint32_t id) { (void)s; (void)id; return NULL; }
const uint8_t *exact_snapshot_text(const void *s, uint32_t id, size_t *n) {
    (void)s;
    if (id >= MAX_NODES || !g_scene.nodes[id].present) { *n = 0; return (const uint8_t *)""; }
    *n = strlen(g_scene.nodes[id].text);
    return (const uint8_t *)g_scene.nodes[id].text;
}
const uint8_t *exact_snapshot_name(void *s, uint32_t id, size_t *n) {
    return exact_snapshot_text(s, id, n);
}
uint32_t exact_snapshot_role(const void *s, uint32_t id) {
    (void)s;
    if (id >= MAX_NODES || !g_scene.nodes[id].present) return 0;
    return g_scene.nodes[id].role;
}
bool exact_snapshot_inert(const void *s, uint32_t id) {
    (void)s;
    if (id >= MAX_NODES || !g_scene.nodes[id].present) return false;
    return g_scene.nodes[id].inert;
}
const uint32_t *exact_snapshot_order(const void *s, size_t *n) {
    (void)s;
    *n = g_scene.order_count;
    return g_scene.order;
}
bool exact_snapshot_has_modal(const void *s) { (void)s; return false; }
void exact_snapshot_scroll_extent(const void *s, uint32_t id, float *w, float *h) {
    (void)s; (void)id;
    *w = 390.0f;
    *h = 1200.0f;
}
const ExactSceneEntry *exact_snapshot_entries(const void *s, size_t *n) { (void)s; *n = 0; return NULL; }
const uint8_t *exact_snapshot_error(const void *s, size_t *n) { (void)s; *n = 0; return (const uint8_t *)""; }
void exact_snapshot_free(void *s) { (void)s; }
const uint32_t *exact_snapshot_all(const void *s, size_t *n) {
    (void)s;
    *n = g_scene.order_count;
    return g_scene.order;
}
int64_t exact_snapshot_place(const void *s, uint32_t id) {
    (void)s;
    for (size_t i = 0; i < g_scene.order_count; ++i) {
        if (g_scene.order[i] == id) return (int64_t)i;
    }
    return -1;
}
const uint32_t *exact_snapshot_children(const void *s, uint32_t id, size_t *n) {
    (void)s;
    if (id >= MAX_NODES || !g_scene.nodes[id].present) { *n = 0; return NULL; }
    *n = g_scene.nodes[id].children_count;
    return g_scene.nodes[id].children;
}
const void *exact_snapshot_row(const void *s, uint32_t table, uint64_t key) {
    (void)s;
    if (key >= MAX_NODES || !g_scene.nodes[key].present) return NULL;
    if (key == g_scene.stacking.node && table == g_scene.stacking_table) return &g_scene.stacking;
    // SceneTable.href == 23, SceneTable.gesture == 24 in scene/tables/scene.json.
    if (g_scene.nodes[key].has_href && (table == 17 || table == 23)) return &g_scene.dummy_side_row;
    if (g_scene.nodes[key].has_gesture && (table == 24 || table == 33)) return &g_scene.dummy_side_row;
    return NULL;
}
uint64_t exact_snapshot_node_table_mask(const void *s, uint32_t node) {
    (void)s;
    if (node >= MAX_NODES || !g_scene.nodes[node].present) return 0;
    uint64_t mask = 0;
    if (node == g_scene.stacking.node) mask |= 1ULL << g_scene.stacking_table;
    if (g_scene.nodes[node].has_href) mask |= (1ULL << 23);
    if (g_scene.nodes[node].has_gesture) mask |= (1ULL << 24);
    return mask;
}
bool exact_snapshot_accepts_target(const void *s, uint32_t node, uint32_t generation) {
    (void)s; (void)node; (void)generation;
    return true;
}
