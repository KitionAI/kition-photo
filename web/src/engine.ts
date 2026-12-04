import type { KitModuleManifest } from '@kition/sdk/editor'

/** The engine, from this package's own folder. */
export function engineManifest(): KitModuleManifest {
  return {
    kitId: 'kit.photo',
    base: new URL('./engine/', document.baseURI).href,
    module: 'kition_photo_kit',
    documentClass: 'PhotoDocument',
    // Layout measures poster type during the agent command, before a type layer
    // exists that could trigger the document's on-demand font loader.
    fonts: [
      './fonts/DroidSansFallbackFull.ttf',
      './fonts/smiley-sans/SmileySans-Oblique.otf',
      './fonts/noto-sans-sc/NotoSansSC-Regular.otf',
    ].map((file) => new URL(file, document.baseURI).href),
  }
}
