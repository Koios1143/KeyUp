/** 這個網址能不能用離線外殼。IP 與 .local 只能用自簽憑證：瀏覽器忘記使用者略過的警告後，
 *  外殼會照樣顯示，警告不再出現，使用者只看到「無法連線」而沒有辦法繼續。 */
export const keepsShell = (host: string) => host === 'localhost' || host === '127.0.0.1' || !(/^[\d.]+$/.test(host) || host.startsWith('[') || host.endsWith('.local') || !host.includes('.'));
