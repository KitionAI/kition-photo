// Edit › Check Spelling and Find and Replace Text by hand: node tests/text-search.mjs [chromium|webkit]
// Each word the dictionary lacks is shown in its line with what it may have meant, and Ignore,
// Change, Change All and Add to Dictionary go on to the next; Find goes from place to place, its
// layer becoming the active one, and every change is one history step.
import { openByHand } from './by-hand.mjs'

const which = process.argv[2] ?? 'chromium'
const hand = await openByHand(which)
const { page, kit, step, until, details, shot, settle } = hand
const id = (name) => kit.getByTestId(name)
const field = (name) => id(name).locator('xpath=descendant-or-self::input')
const engine = async (command, params) => (await hand.run(command, params)).completed[0].result
const history = async () => (await details()).history.length
const active = async () => (await details()).activeLayer
const words = async (layer) => (await engine('text.info', { layer })).text
const says = (name, text) => until(async () => (await id(name).innerText()).replace(/\s+/g, ' ').includes(text), 30)
const invoke = async (command) => {
  await id('photo-menu-Edit').click()
  await id(`photo-cmd-${command}`).click()
  await id('photo-dialog').waitFor()
}

try {
  const first = (await engine('text.add', { text: 'Teh quick brwon fox', x: 80, y: 200, fontSize: 48 })).layer
  const second = (await engine('text.add', { text: '春天 brwon dog, Kition', x: 80, y: 320, fontSize: 48 })).layer
  await settle()
  const start = await history()

  // ---------------------------------------------------------------- Check Spelling
  await invoke('edit.checkSpelling')
  const seenWord = async () => (await id('photo-dialog-word').count()) ? id('photo-dialog-word').innerText() : ''
  const order = []
  await until(async () => (await seenWord()) !== '', 30)
  await shot('spelling')
  const total = Number((await id('photo-dialog-status').innerText()).match(/\d+/)?.[0])
  step('the dialog opens on a word the dictionary lacks, and says how many there are', total === 4 && ['Teh', 'brwon', 'Kition'].includes(await seenWord()), `${total} ${await seenWord()}`)
  step('its line is shown with the word marked, and its layer is the active one', (await id('photo-dialog-place').locator('mark').innerText()) === (await seenWord()) && [first, second].includes(await active()))
  for (let i = 0; i < 6; i += 1) {
    const word = await seenWord()
    if (!word) break
    order.push(word)
    const before = await id('photo-dialog-status').innerText()
    if (word === 'Teh') {
      await field('photo-dialog-replace').fill('The')
      await id('photo-dialog-ok').click()
    } else if (word === 'brwon') {
      await field('photo-dialog-replace').fill('brown')
      await id('photo-dialog-change-all').click()
    } else await id('photo-dialog-add-word').click()
    await until(async () => (await id('photo-dialog-status').innerText()) !== before, 30)
  }
  step('Change, Change All and Add to Dictionary go on until nothing is left', order.length === 3 && (await says('photo-dialog-status', 'Spell check complete.')), order.join(' '))
  step('the words are changed in both layers, the added one is kept as it is', (await words(first)) === 'The quick brown fox' && (await words(second)) === '春天 brown dog, Kition', `${await words(first)} | ${await words(second)}`)
  await id('photo-dialog-cancel').click()
  step('two changes are two history steps', (await history()) === start + 2, `${start} ${await history()}`)
  await invoke('edit.checkSpelling')
  step('a word added to the dictionary is not asked about again', await says('photo-dialog-status', 'Spell check complete.'))
  await id('photo-dialog-cancel').click()

  // ---------------------------------------------------------------- Find and Replace Text
  await invoke('edit.findAndReplaceText')
  step('nothing to find yet: Find Next and Change wait', (await id('photo-dialog-ok').isDisabled()) && (await id('photo-dialog-change').isDisabled()))
  await field('photo-dialog-find').fill('brown')
  await field('photo-dialog-replace').fill('red')
  await field('photo-dialog-find').press('Enter')
  await id('photo-dialog-place').waitFor()
  const at = await active()
  step('Enter finds the first place, marked in its line', (await id('photo-dialog-place').locator('mark').innerText()) === 'brown' && [first, second].includes(at), await id('photo-dialog-place').innerText())
  await shot('find')
  await id('photo-dialog-ok').click()
  step("Find Next goes to the other layer's, which becomes the active one", await until(async () => (await active()) !== at && [first, second].includes(await active()), 30))
  const here = await active()
  await id('photo-dialog-changeFind').click()
  step('Change/Find changes this one and shows the next', (await until(async () => (await words(here)).includes('red') && (await active()) !== here, 30)) && (await words(at)).includes('brown'), `${await words(here)} | ${await words(at)}`)
  await id('photo-dialog-change').click()
  step('Change changes the one that is shown', await until(async () => (await words(at)).includes('red'), 30), await words(at))
  await id('photo-dialog-ok').click()
  step('when nothing is left it says so', await says('photo-dialog-status', 'Nothing found.'))
  await field('photo-dialog-find').fill('RED')
  await field('photo-dialog-replace').fill('grey')
  await id('photo-dialog-changeAll').click()
  step('Change All changes every place and counts them', (await says('photo-dialog-status', 'Changed 2 in 2 layers.')) && (await words(first)) === 'The quick grey fox', await id('photo-dialog-status').innerText())
  step('every change was one step', (await history()) === start + 5, `${start} ${await history()}`)
  await id('photo-dialog-cancel').click()
  await page.keyboard.press('ControlOrMeta+z')
  await settle()
  step('Undo takes Change All back at once', (await words(first)) === 'The quick red fox' && (await words(second)) === '春天 red dog, Kition', `${await words(first)} | ${await words(second)}`)
} catch (error) {
  step('the walk finished', false, String(error).slice(0, 300))
}
process.exit((await hand.close()) ? 1 : 0)
