# `ls5d-m2-pair`：`D1`/`D2`/`D3`/`D5` 汇总

范围：`docs/programdb/design/l2-slice-datatype-settings-design.md` §4.2.2（依据
`docs/ls5d-m2-closure-criteria` commit `794a6ccc0d`）的 `D1`、`D2`、`D3`、`D5`。
明细读数在 `<corpus>/<leg>/`；本文件只给汇总结论与关键值。

## `D1` 两腿构造负载 digest 对（16/16 PASS）

| 表 | count | keyfnv | bodyfnv |
|---|---:|---|---|
| `Default Settings` | 4 | `96d624c4b77cd825` | `1d2993befe23447c` |
| `Default Settings Names` | 4 | `1043931d56b22159` | `32191e5404741441` |
| `Instance Settings` | 4 | `96d624c4b77cd825` | `1d2993befe23447c` |
| `Instance Settings Names` | 4 | `1043931d56b22159` | `32191e5404741441` |

`npp`/`node` 与 `java`/`native` 均逐字节相同；`count=4>0`。

## `D2` 索引兄弟（8/8 PASS）

`count(<主表>#0)=count(<主表>)=4`；`#0` digest
`keyfnv=a00409281a6d9504 bodyfnv=cbf29ce484222325`；AssociationID 多重集排序后
`a_count=b_count=4`、`a_fnv=b_fnv=2c5af3b62fc955ec`、`equal=1`；两腿 `#0` 同。

## `D3` 名索引（8/8 PASS）

首个 name index `1`（`N1=1,N2=2,N3=3,N4=4`）；删主行（区间删 + 批量清空）前后名表
digest 均 `count=4 keyfnv=1043931d56b22159 bodyfnv=32191e5404741441`、`equal=true`；
两腿名表 digest 同。

## `D5` undo/redo（4/4 PASS）

每语料每写腿 1 轮：`写负载 → saveAs(baseline,false) → undo（不读中间态）→ redo →
saveAs(final,false)`。四轮的 baseline 与 final 六项 digest 全同；同一 `.gbf` 连续两次
`dbdump --digest` 输出逐字节同（`*-digest-1.txt` vs `*-digest-2.txt`）。
`undoredo-payload.log` 均含 `UNDO true REDO true`。
