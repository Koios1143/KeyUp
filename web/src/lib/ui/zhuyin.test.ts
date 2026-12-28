import { expect, it } from 'vitest';
import { asZhuyin, zhuyin } from './zhuyin';

it('converts pinyin the same way as the server library', () => {
  for (const [p, z] of [
    ['zhōng', 'ㄓㄨㄥ'],
    ['de', '˙ㄉㄜ'],
    ['lǜ', 'ㄌㄩˋ'],
    ['yǔ', 'ㄩˇ'],
    ['shì', 'ㄕˋ'],
    ['wǒ', 'ㄨㄛˇ'],
    ['xiǎng', 'ㄒㄧㄤˇ'],
    ['yuè', 'ㄩㄝˋ'],
    ['jūn', 'ㄐㄩㄣ'],
    ['yīng', 'ㄧㄥ'],
    ['yòng', 'ㄩㄥˋ'],
    ['yǒu', 'ㄧㄡˇ'],
    ['ér', 'ㄦˊ'],
    ['ài', 'ㄞˋ'],
    ['wēng', 'ㄨㄥ'],
    ['wèi', 'ㄨㄟˋ'],
    ['guì', 'ㄍㄨㄟˋ'],
    ['zì', 'ㄗˋ'],
    ['yīn', 'ㄧㄣ'],
    ['nǚ', 'ㄋㄩˇ'],
    ['qù', 'ㄑㄩˋ'],
    ['wú', 'ㄨˊ'],
  ])
    expect(zhuyin(p), p).toBe(z);
});
it('leaves everything else as it is', () => {
  for (const x of ['ngok6', 'さくら', 'ㄞˋ', 'hello', '']) expect(asZhuyin(x), x).toBe(x);
  expect(asZhuyin('yīn yuè')).toBe('ㄧㄣ ㄩㄝˋ');
});
