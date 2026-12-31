/** A previewer in an app: its one place is empty until the app hands over a converted upload. */
export default {
  name: 'model-preview',
  package: 'exact-game-model-preview',
  title: 'Model preview',
  tier: 'capabilities',
  seed: 1,
  shaders: 'lit 3D models and tone mapping in fixture.wasm',
  start: options => ({}),
  keys: {},
  // A person can also give the app a .glb, whose larger pictures the page makes smaller.
  glb: { large_pictures: 'shrink' },
  // The stable standard library is not built for size.
  allowances: { stable: { sort: 16_682 } },
  // Names a delivery still holds until the engine's owners of them change. Each list only falls.
  namesHeld: {
    nightly: ['Args', 'Entity', 'Environment', 'Fill', 'ModelLook', 'Pose', 'Quat', 'Solid', 'Vec3'],
    stable: ['Args', 'Entity', 'Environment', 'Fill', 'ModelLook', 'Pose', 'Quat', 'Solid', 'Vec3', 'WorldPose'],
  },
  embed: { html: 'web/embed.html' },
};
