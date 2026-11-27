//! Structured observations made by the initiating planning client.

/// An observation for one Project, not a commit pin or a working-tree snapshot.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PlanningContext {
    Available { repository: String, branch: String },
    Unavailable { reason: String },
}

/// Associates an observation with the immutable qualified Project reference.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct ProjectPlanningContext {
    pub project: String,
    pub context: PlanningContext,
}

impl ProjectPlanningContext {
    /// Validate an observation before accepting it at a public boundary.
    ///
    /// # Errors
    /// Rejects unqualified Project identities and empty observation fields.
    pub fn validate(&self) -> Result<(), crate::RegistrationError> {
        crate::projects::ProjectReference::parse(&self.project)?;
        let valid = match &self.context {
            PlanningContext::Available { repository, branch } => {
                !repository.trim().is_empty() && !branch.trim().is_empty()
            }
            PlanningContext::Unavailable { reason } => !reason.trim().is_empty(),
        };
        if !valid {
            return Err(crate::RegistrationError::new(
                "invalid-planning-context",
                "planning context requires a repository and branch or a reason for unavailability",
            ));
        }
        Ok(())
    }
}

/// A source Record's immutable scope and currently persisted planning observations.
pub struct PlanningSource<'a> {
    pub record_id: u64,
    pub projects: &'a [String],
    pub observations: &'a [ProjectPlanningContext],
}

/// The result of considering source Records for a single Spec Project.
#[derive(Debug, Eq, PartialEq)]
pub enum SourcePlanningContext {
    NoApplicableSources,
    Unresolved,
    Inherited {
        context: PlanningContext,
        source_ids: Vec<u64>,
    },
}

/// Resolve only unanimous, available source observations. Missing observations and
/// unavailable observations are insufficient, not permission to pick another source.
#[must_use]
pub fn inherit_from_sources(
    project: &str,
    sources: &[PlanningSource<'_>],
) -> SourcePlanningContext {
    let mut context = None;
    let mut source_ids = Vec::new();
    for source in sources
        .iter()
        .filter(|source| source.projects.iter().any(|p| p == project))
    {
        let mut observations = source
            .observations
            .iter()
            .filter(|item| item.project == project);
        let Some(observation) = observations.next() else {
            return SourcePlanningContext::Unresolved;
        };
        if observations.next().is_some()
            || !matches!(observation.context, PlanningContext::Available { .. })
        {
            return SourcePlanningContext::Unresolved;
        }
        if context
            .as_ref()
            .is_some_and(|previous| previous != &observation.context)
        {
            return SourcePlanningContext::Unresolved;
        }
        context = Some(observation.context.clone());
        source_ids.push(source.record_id);
    }
    match context {
        None => SourcePlanningContext::NoApplicableSources,
        Some(context) => {
            source_ids.sort_unstable();
            source_ids.dedup();
            SourcePlanningContext::Inherited {
                context,
                source_ids,
            }
        }
    }
}

/// Validate that observations can only describe Projects in the Record's scope.
///
/// # Errors
/// Rejects invalid observations, duplicate Projects and out-of-scope Projects.
pub fn validate_scope(
    observations: &[ProjectPlanningContext],
    project_slugs: &[String],
) -> Result<(), crate::RegistrationError> {
    let mut seen = std::collections::HashSet::new();
    for observation in observations {
        observation.validate()?;
        if !project_slugs.contains(&observation.project) || !seen.insert(&observation.project) {
            return Err(crate::RegistrationError::new(
                "invalid-planning-context-scope",
                "planning context Projects must be unique and belong to the Record scope",
            ));
        }
    }
    Ok(())
}

/// Fill missing Project observations without inventing checkout facts.
#[must_use]
pub fn with_unavailable_projects(
    observations: &[ProjectPlanningContext],
    project_slugs: &[String],
) -> Vec<ProjectPlanningContext> {
    let mut completed = observations.to_vec();
    for project in project_slugs {
        if !observations
            .iter()
            .any(|observation| &observation.project == project)
        {
            completed.push(ProjectPlanningContext {
                project: project.clone(),
                context: PlanningContext::Unavailable {
                    reason: "initiating client supplied no checkout observation".into(),
                },
            });
        }
    }
    completed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inheritance_requires_unanimous_applicable_sources() {
        let projects = vec!["workspace/project".to_string()];
        let other = vec!["workspace/other".to_string()];
        let observation = ProjectPlanningContext {
            project: projects[0].clone(),
            context: PlanningContext::Available {
                repository: "repo".into(),
                branch: "feature".into(),
            },
        };
        let changed = ProjectPlanningContext {
            context: PlanningContext::Available {
                repository: "repo".into(),
                branch: "other".into(),
            },
            ..observation.clone()
        };
        let a = PlanningSource {
            record_id: 2,
            projects: &projects,
            observations: std::slice::from_ref(&observation),
        };
        let b = PlanningSource {
            record_id: 1,
            projects: &projects,
            observations: std::slice::from_ref(&observation),
        };
        assert_eq!(
            inherit_from_sources(&projects[0], &[a, b]),
            SourcePlanningContext::Inherited {
                context: observation.context.clone(),
                source_ids: vec![1, 2]
            }
        );
        let a = PlanningSource {
            record_id: 2,
            projects: &projects,
            observations: std::slice::from_ref(&observation),
        };
        let b = PlanningSource {
            record_id: 1,
            projects: &projects,
            observations: std::slice::from_ref(&changed),
        };
        assert_eq!(
            inherit_from_sources(&projects[0], &[a, b]),
            SourcePlanningContext::Unresolved
        );
        let missing = PlanningSource {
            record_id: 3,
            projects: &projects,
            observations: &[],
        };
        assert_eq!(
            inherit_from_sources(&projects[0], &[missing]),
            SourcePlanningContext::Unresolved
        );
        let unrelated = PlanningSource {
            record_id: 4,
            projects: &other,
            observations: &[],
        };
        assert_eq!(
            inherit_from_sources(&projects[0], &[unrelated]),
            SourcePlanningContext::NoApplicableSources
        );
    }

    #[test]
    fn unavailable_source_blocks_inheritance_and_copied_values_are_owned() {
        let projects = vec!["workspace/project".to_owned()];
        let mut observation = ProjectPlanningContext {
            project: projects[0].clone(),
            context: PlanningContext::Available {
                repository: "repo".into(),
                branch: "feature".into(),
            },
        };
        let copied = inherit_from_sources(
            &projects[0],
            &[PlanningSource {
                record_id: 1,
                projects: &projects,
                observations: std::slice::from_ref(&observation),
            }],
        );
        observation.context = PlanningContext::Unavailable {
            reason: "detached".into(),
        };
        assert_eq!(
            copied,
            SourcePlanningContext::Inherited {
                context: PlanningContext::Available {
                    repository: "repo".into(),
                    branch: "feature".into()
                },
                source_ids: vec![1],
            }
        );
        assert_eq!(
            inherit_from_sources(
                &projects[0],
                &[PlanningSource {
                    record_id: 1,
                    projects: &projects,
                    observations: std::slice::from_ref(&observation),
                }]
            ),
            SourcePlanningContext::Unresolved
        );
    }

    #[test]
    fn observations_must_be_unique_and_in_scope() {
        let observation = ProjectPlanningContext {
            project: "workspace/project".into(),
            context: PlanningContext::Unavailable {
                reason: "no checkout".into(),
            },
        };
        let scope = vec!["workspace/project".into()];
        assert!(validate_scope(std::slice::from_ref(&observation), &scope).is_ok());
        assert!(validate_scope(&[observation.clone(), observation.clone()], &scope).is_err());
        assert!(validate_scope(&[observation], &["workspace/other".into()]).is_err());
        assert!(validate_scope(&[], &scope).is_ok());
    }

    #[test]
    fn observations_round_trip_as_structured_json() {
        let observations = vec![
            ProjectPlanningContext {
                project: "workspace/one".into(),
                context: PlanningContext::Available {
                    repository: "/checkout".into(),
                    branch: "feature/planning".into(),
                },
            },
            ProjectPlanningContext {
                project: "workspace/two".into(),
                context: PlanningContext::Unavailable {
                    reason: "detached HEAD".into(),
                },
            },
        ];
        let value = serde_json::to_value(&observations).unwrap();
        assert_eq!(value[0]["context"]["status"], "available");
        assert_eq!(value[0]["context"]["branch"], "feature/planning");
        assert_eq!(value[1]["context"]["status"], "unavailable");
        assert_eq!(value[1]["context"]["reason"], "detached HEAD");
        assert_eq!(
            serde_json::from_value::<Vec<ProjectPlanningContext>>(value).unwrap(),
            observations
        );
    }

    #[test]
    fn validates_project_and_observation_fields() {
        let available = ProjectPlanningContext {
            project: "workspace/project".into(),
            context: PlanningContext::Available {
                repository: "/checkout".into(),
                branch: "feature".into(),
            },
        };
        assert!(available.validate().is_ok());
        let unavailable = ProjectPlanningContext {
            context: PlanningContext::Unavailable {
                reason: "detached HEAD".into(),
            },
            ..available.clone()
        };
        assert!(unavailable.validate().is_ok());
        assert!(
            ProjectPlanningContext {
                project: "project".into(),
                ..available.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            ProjectPlanningContext {
                context: PlanningContext::Available {
                    repository: " ".into(),
                    branch: "main".into()
                },
                ..available.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            ProjectPlanningContext {
                context: PlanningContext::Available {
                    repository: "/checkout".into(),
                    branch: String::new()
                },
                ..available.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            ProjectPlanningContext {
                context: PlanningContext::Unavailable { reason: " ".into() },
                ..available
            }
            .validate()
            .is_err()
        );
    }
}
