import type zh from '../zh-Hant/playlists';
import type { Same } from '../index';

export default {
  title: '歌单', mine: '我的歌单', shared: '其他人分享的歌单', create: '新建歌单', create_do: '创建', name: '歌单名称', name_required: '请输入歌单名称', edit: '编辑歌单', visibility: '谁可以使用', cover_hint: '封面由前四首歌组成，调整顺序就会改变。',
  vis: { private: '只有自己', shared: '大家可看', open: '大家可编辑' }, vis_hint: { private: '其他人看不到这个歌单。', shared: '同一台主机的人都能查看和点歌，只有你能修改。', open: '同一台主机的成员都能加歌、排序和移除。' },
  empty: '还没有歌单', empty_hint: '把要唱的歌先排好，到时可以整个加入待唱列表。', empty_guest: '当前没有共享的歌单', sign_in_hint: '登录后可以创建自己的歌单。', load_failed: '无法加载歌单', gone: '找不到这个歌单', gone_hint: '可能已被删除，或已取消分享。', back: '所有歌单',
  summary: '{n} 首，{t}', by: '{name} 创建', ready: '{ready} / {n} 首可以唱', no_songs: '这个歌单还没有歌曲', no_songs_hint: '从曲库加入，或导入新的歌曲。', no_songs_view: '创建者还没有加入歌曲。',
  play: '全部点歌', shuffle: '随机点歌', export: '导出', add_songs: '加入歌曲', import: '导入新歌曲', select: '选择', select_done: '完成', select_all: '全选', select_none: '取消全选', selected: '已选 {n} 首', select_one: '选择“{title}”', add_selected: '点歌', remove_selected: '移除', to_other: '加入其他歌单',
  queued_n: '已加入 {n} 首到待唱列表', queued_some: '已加入 {n} 首，另外 {m} 首因重复、达到上限或列表已满而未加入', queued_none: '没有加入任何歌曲', not_ready: '还不能播放', nothing_ready: '还没有可以唱的歌曲',
  delete: '删除歌单', delete_q: '删除“{name}”？', delete_h: '删除后无法恢复。歌曲仍会保留在曲库中。', deleted: '已删除“{name}”', removed: '已从歌单移除“{title}”', removed_n: '已从歌单移除 {n} 首', undo: '撤销', more: '“{title}”的更多操作', move: '调整“{title}”的顺序，可用上下方向键',
  dup: '有 {n} 首重复的歌曲', dup_clean: '移除重复', dup_h: '每首歌只保留最前面的一条。', key_auto: '自动', key_hint: '从这个歌单点歌时使用。选“自动”时会根据演唱者的音域建议。', key_use_auto: '改回自动', next: '插播', remove: '从歌单移除',
  failed: '导入失败', see_import: '查看导入', readonly: '只有创建者可以修改这个歌单。', readonly_guest: '访客只能查看和点歌。',
  search: '搜索曲库', search_none: '曲库里没有找到“{q}”', in_list: '已在歌单', add_one: '加入“{title}”', add_again: '再加一次“{title}”', added: '已加入“{title}”', more_results: '显示更多',
  add_to: '加入歌单', add_to_n: '将 {n} 首歌加入歌单', new_and_add: '创建并加入', added_to: '已加入“{name}”', added_to_n: '已加入 {n} 首到“{name}”', exists: '“{name}”已经有这首歌', exists_n: '“{name}”已经有其中 {n} 首', add_anyway: '仍要加入', skip_dups: '跳过重复的歌', no_editable: '还没有可以加入的歌单', guest_add: '登录后才能把歌曲加入歌单。',
  exp: { title: '导出歌曲', hint: '生成一个 .kara 文件。在另一台电脑上导入后可以直接演唱，不需要重新处理。', video: '包含视频', original: '包含原曲', original_hint: '包含后可以在另一台电脑上重新分离人声。', size: '{n} 首，大约 {size}', skipped: '不包含仍在处理的 {n} 首。', go: '导出', started: '已开始下载', started_some: '已开始下载，有 {n} 首无法导出', guest: '登录后才能导出。' },
} satisfies Same<typeof zh>;
