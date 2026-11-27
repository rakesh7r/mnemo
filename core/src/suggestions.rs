use crate::centroids::{cosine, normalize, ConversationCentroid};
use crate::types::{CoreError, Result};
use std::collections::BTreeMap;

#[derive(Debug)]
pub struct ClusterSuggestion {
    pub title: String,
    pub members: Vec<(String, f64)>,
}

pub const BOARD_SIMILARITY: f64 = 0.78;

pub fn cluster_suggestions(
    input: &[ConversationCentroid],
    threshold: f64,
) -> Result<Vec<ClusterSuggestion>> {
    if !(0.0..=1.0).contains(&threshold) {
        return Err(CoreError::InvalidInput);
    }
    struct Cluster<'a> {
        sum: Vec<f64>,
        center: Vec<f64>,
        rows: Vec<&'a ConversationCentroid>,
    }
    let mut ordered: Vec<_> = input.iter().collect();
    ordered.sort_by(|a, b| a.id.cmp(&b.id));
    ordered.dedup_by(|a, b| a.id == b.id);
    let mut clusters: Vec<Cluster<'_>> = Vec::new();
    for row in ordered {
        let best = clusters
            .iter()
            .enumerate()
            .map(|(index, cluster)| (index, cosine(&cluster.center, &row.values)))
            .filter(|(_, score)| *score >= threshold)
            .max_by(|(ai, a), (bi, b)| a.total_cmp(b).then_with(|| bi.cmp(ai)));
        if let Some((index, _)) = best {
            let cluster = &mut clusters[index];
            for (value, component) in cluster.sum.iter_mut().zip(&row.values) {
                *value += component;
            }
            cluster.center.clone_from(&cluster.sum);
            normalize(&mut cluster.center);
            cluster.rows.push(row);
        } else {
            clusters.push(Cluster {
                sum: row.values.clone(),
                center: row.values.clone(),
                rows: vec![row],
            });
        }
    }
    Ok(clusters
        .into_iter()
        .filter(|cluster| cluster.rows.len() >= 3)
        .take(20)
        .map(|cluster| {
            let mut terms = BTreeMap::new();
            for row in &cluster.rows {
                for term in row
                    .title
                    .split(|ch: char| !ch.is_alphanumeric())
                    .map(str::to_lowercase)
                {
                    if term.chars().count() > 3
                        && !["with", "from", "this", "that", "chat", "conversation"]
                            .contains(&term.as_str())
                    {
                        *terms.entry(term).or_insert(0) += 1;
                    }
                }
            }
            let mut terms: Vec<_> = terms.into_iter().collect();
            terms.sort_by(|(at, an), (bt, bn)| bn.cmp(an).then_with(|| at.cmp(bt)));
            let title: Vec<_> = terms.into_iter().take(3).map(|(term, _)| term).collect();
            let title = if title.is_empty() {
                "Related conversations".to_owned()
            } else {
                title.join(" ")
            };
            ClusterSuggestion {
                title,
                members: cluster
                    .rows
                    .into_iter()
                    .map(|row| (row.id.clone(), cosine(&cluster.center, &row.values)))
                    .collect(),
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greedy_clusters_group_three_related_conversations() {
        let input: Vec<_> = (0..4)
            .map(|n| ConversationCentroid {
                id: n.to_string(),
                title: if n < 3 { "Swift packaging" } else { "Invoice" }.into(),
                values: if n < 3 {
                    vec![1.0, 0.0]
                } else {
                    vec![0.0, 1.0]
                },
            })
            .rev()
            .collect();
        let candidates = cluster_suggestions(&input, BOARD_SIMILARITY).unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(
            candidates[0]
                .members
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>(),
            ["0", "1", "2"]
        );
        assert!(candidates[0].title.contains("swift"));
        assert!(cluster_suggestions(&input, 3.0).is_err());
    }
}
