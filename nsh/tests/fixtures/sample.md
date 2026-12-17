# 算法笔记

本文记录一次最短路径的实现与验证过程。段落较长时会自动两端对齐，中文与西文混排时字距保持稳定。

## 问题

给定带权有向图 $G=(V,E)$，求单源最短路。

- 边权非负时用 Dijkstra
- 存在负权时用 Bellman-Ford
  - 复杂度 $O(VE)$

## 实现

```rust
fn dijkstra(graph: &Graph, from: Node) -> Vec<Option<Cost>> {
    let mut dist = vec![None; graph.len()];
    dist[from] = Some(0);
    dist
}
```

> 注意：Dijkstra 不能处理负权边。

| 算法 | 复杂度 | 负权 |
| --- | --- | --- |
| Dijkstra | O(E log V) | 否 |
| Bellman-Ford | O(VE) | 是 |

## 结论

在稠密图上两者差距明显。脚注见文末[^n]。

[^n]: 实测数据来自 LeetCode 743 的样例。
