/** Extracted from the unmodified Java 26.2 client, SHA-1 in evidence.json.
 * Keep world-space rules here; UI sizing must not change player/nameplate proportions.
 */
export const VANILLA_26_2 = Object.freeze({
  version: "26.2",
  playerScale: Math.fround(0.9375),
  modelTranslation: Math.fround(1.501),
  modelPixel: 1 / 16,
  standingHeight: Math.fround(1.8),
  nameAttachmentOffset: 0.5,
  namePixel: Math.fround(0.025),
  glyphAscent: 7,
  glyphHeight: 8,
  spaceAdvance: 4,
  backgroundAlpha: 63 / 255,
  textShadow: false,
  fov: 70,
});
export const NAME_ANCHOR_Y =
  VANILLA_26_2.standingHeight + VANILLA_26_2.nameAttachmentOffset;
export const MODEL_HEAD_TOP =
  VANILLA_26_2.playerScale * (VANILLA_26_2.modelTranslation + 0.5);
