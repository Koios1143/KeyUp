import type { Role } from '@/lib/api/types';

/** PIN 一律是數字，手機的數字鍵盤才輸入得了。其他裝置能連線時，伺服器要求擁有者至少 6 位；介面一律這樣要求，之後開放連線就不用再改。 */
export const pinMin = (role: Role | undefined) => (role === 'owner' ? 6 : 4);
export const pinOk = (pin: string, min: number) => /^\d+$/.test(pin) && pin.length >= min && pin.length <= 32;
