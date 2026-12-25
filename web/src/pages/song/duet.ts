/** 這首歌是不是對唱：由程式判斷，或使用者指定。 */
export const MARKS = ['auto', 'yes', 'no'] as const;
export type DuetMark = (typeof MARKS)[number];
export const markOf = (duet: boolean | null | undefined): DuetMark => (duet == null ? 'auto' : duet ? 'yes' : 'no');
export const saidOf = (m: DuetMark): boolean | null => (m === 'auto' ? null : m === 'yes');
