/** Whether this song is a duet: judged by the program, or specified by the user. */
export const MARKS = ['auto', 'yes', 'no'] as const;
export type DuetMark = (typeof MARKS)[number];
export const markOf = (duet: boolean | null | undefined): DuetMark =>
  duet == null ? 'auto' : duet ? 'yes' : 'no';
export const saidOf = (m: DuetMark): boolean | null => (m === 'auto' ? null : m === 'yes');
