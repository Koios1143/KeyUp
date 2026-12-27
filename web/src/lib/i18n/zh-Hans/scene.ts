import type zh from '../zh-Hant/scene';
import type { Same } from '../index';
export default {
  title: '使用场景', now: '使用中', open: '使用场景：{name}', pick: '选择场景',
  name: { personal: '自己唱', console: '客厅', party: '聚会', friends: '和远方朋友', server: '服务器' },
  about: { personal: '一个人用电脑练歌或评分', console: '接电视或音箱，用手机点歌', party: '很多人轮流，自动接下一首', friends: '每个人在自己家，一起唱同一首', server: '整天开着，给其他设备使用' },
  needs: { personal: '耳机或音箱、麦克风（可选）', console: '电视、音箱、麦克风', party: '电视、音箱、麦克风', friends: '每个人都要有耳机和麦克风', server: '长期开机的电脑或 NAS' },
  change: '切换后会改变这 {n} 项，其他设置都不变。', same: '设置和现在完全相同，切换后不会改变任何项目。', using: '现在用的就是这个场景，设置都是默认值。', custom: '现在用的就是这个场景，有 {n} 项和默认值不同。',
  keep: '用“{name}”时改过的设置会记住，切回去就恢复。', again: '这是上次用“{name}”时的设置。', closes: '开着的在线房间会关闭，邀请链接也会失效。', opens: '切换后会开好一个一起唱同一首的房间，接着就能邀请朋友。',
  go: '切换到“{name}”', tune: '调整这 {n} 项', reset: '恢复默认值', more: '其他设置', done: '已切换到“{name}”', restored: '已恢复默认值', no_room: '已切换，但房间没有开成：{e}', owner: '只有拥有者能切换使用场景', change_it: '更换场景',
  item: { play: '音乐从哪里播放', start: '打开后的画面', monitor: '监听自己的声音', online_rooms: '外面连进来', lan: '同一个 Wi-Fi 的设备', https: '手机的加密连接', phone_remote: '用手机点歌和遥控', guests: '没有账号的人', approve_accounts: '新注册的账号', fair_queue: '点歌顺序', max_per_person: '每人最多排几首', autoplay: '一首唱完之后', show_result_ms: '成绩显示多久', microphone: '这台电脑的麦克风', public_api: '给其他程序用的 API' },
  play: { here: '这台电脑的音箱', stage: '打开舞台的设备', each: '每个人自己的设备' },
  start: { songs: '选歌', stage: '舞台', room: '房间' },
  monitor: { off: '关闭', software: '开启，请戴耳机', hardware: '由声卡播放' },
  https: { off: '关闭', self_signed: '开启，手机才能当麦克风', custom: '用自己的证书', tailscale: '用 Tailscale 的证书' },
  on: { online_rooms: '有邀请链接才能进来', lan: '可以连进来', phone_remote: '开启', guests: '可以点歌', approve_accounts: '你同意后才能用', fair_queue: '大家轮流', autoplay: '自动播下一首', microphone: '使用', public_api: '开启' },
  off: { online_rooms: '不允许', lan: '连不进来', phone_remote: '关闭', guests: '不能加入', approve_accounts: '马上就能用', fair_queue: '先点的先唱', autoplay: '停下来等', microphone: '不使用', public_api: '关闭' },
} satisfies Same<typeof zh>;
