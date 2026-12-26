/**
 * The faces the page shows a family of the Type tool's list in, in kition-resources' manifest format
 * (`family | style | file | scripts`): files the kit brings, each by its path in `resources.lock.json`.
 * The engine has a list of its own (`crates/support/text/src/package.rs`) and names the files its type needs.
 */
export const MANIFEST = `
NanumGothic | Regular | fonts/nanum-gothic/NanumGothic-Regular.ttf | Hang
Smiley Sans | Oblique | fonts/smiley-sans/SmileySans-Oblique.otf | Hans
Arimo | Regular | fonts/arimo/Arimo-Variable.ttf | Latn
Arimo | Italic | fonts/arimo/Arimo-Italic-Variable.ttf | Latn
Carlito | Regular | fonts/carlito/Carlito-Regular.ttf | Latn
Carlito | Bold | fonts/carlito/Carlito-Bold.ttf | Latn
Carlito | Italic | fonts/carlito/Carlito-Italic.ttf | Latn
Carlito | Bold Italic | fonts/carlito/Carlito-BoldItalic.ttf | Latn
Bricolage Grotesque | Regular | fonts/bricolage-grotesque/BricolageGrotesque-Variable.ttf | Latn
Lora | Regular | fonts/lora/Lora-Variable.ttf | Latn,Cyrl
Tinos | Regular | fonts/tinos/Tinos-Regular.ttf | Latn
Tinos | Bold | fonts/tinos/Tinos-Bold.ttf | Latn
Tinos | Italic | fonts/tinos/Tinos-Italic.ttf | Latn
Tinos | Bold Italic | fonts/tinos/Tinos-BoldItalic.ttf | Latn
Caladea | Regular | fonts/caladea/Caladea-Regular.ttf | Latn
Caladea | Bold | fonts/caladea/Caladea-Bold.ttf | Latn
Caladea | Italic | fonts/caladea/Caladea-Italic.ttf | Latn
Caladea | Bold Italic | fonts/caladea/Caladea-BoldItalic.ttf | Latn
Cousine | Regular | fonts/cousine/Cousine-Regular.ttf | Latn
Cousine | Bold | fonts/cousine/Cousine-Bold.ttf | Latn
Cousine | Italic | fonts/cousine/Cousine-Italic.ttf | Latn
Cousine | Bold Italic | fonts/cousine/Cousine-BoldItalic.ttf | Latn
Ma Shan Zheng | Regular | fonts/ma-shan-zheng/MaShanZheng-Regular.ttf | Hans
Shippori Mincho | Regular | fonts/shippori-mincho/ShipporiMincho-Regular.ttf | Jpan
BIZ UDMincho | Regular | fonts/biz-udmincho/BIZUDMincho-Regular.ttf | Jpan
BIZ UDPGothic | Regular | fonts/biz-udpgothic/BIZUDPGothic-Regular.ttf | Jpan
Noto Sans Arabic | Regular | fonts/noto-sans-arabic/NotoSansArabic-Variable.ttf | Arab
Noto Sans SC | Regular | fonts/noto-sans-sc/NotoSansSC-Regular.otf | Hans
`
