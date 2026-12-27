/** 新的 PIN 至少幾位。其他裝置能連線時，伺服器要求擁有者至少 6 位；介面對所有人都用同一個規則，之後開放連線或換成擁有者也不用再改。以前設定的 4 位 PIN 仍然可以登入。 */
export const PIN_MIN = 6;
/** PIN 一律是數字，手機的數字鍵盤才輸入得了。 */
export const pinOk = (pin: string) =>
  /^\d+$/.test(pin) && pin.length >= PIN_MIN && pin.length <= 32;
