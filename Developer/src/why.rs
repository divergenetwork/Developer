//! Why this tool asks something of the civilization: the justification
//! every request of its carries, for the authorizer to read.
//!
//! The rules:
//!
//! 1. **Every request says what is done and for whom**: the agent that
//!    called this tool, or whose tool this is.
//! 2. **One that makes, changes, deletes, messages, runs or reaches into
//!    something says the agent's own reason too**, which every such tool
//!    takes as `justification`.
//! 3. **It never says a token, an argument or a query's result.**

use crate::sandboxes::Owner;

/// Whom a request is made for, and why.
#[derive(Debug, Clone, Copy)]
pub struct For<'a> {
    /// The agent.
    owner: &'a Owner,
    /// What the agent gave as its reason, where it was asked for one.
    reason: Option<&'a str>,
    /// What else whoever judges it should know.
    note: Option<&'a str>,
}

impl<'a> For<'a> {
    /// For `owner`, which gave no reason: a read, or this tool's own
    /// upkeep.
    pub fn agent(owner: &'a Owner) -> For<'a> {
        For { owner, reason: None, note: None }
    }

    /// For `owner`, for the reason it gave. One that says nothing is an
    /// error.
    pub fn asked(owner: &'a Owner, reason: &'a str) -> Result<For<'a>, String> {
        let reason = reason.trim();
        if reason.is_empty() {
            return Err("`justification` says why, for whoever authorizes it, and is empty".to_string());
        }
        Ok(For { owner, reason: Some(reason), note: None })
    }

    /// With `note` beside it.
    pub fn noting(self, note: &'a str) -> For<'a> {
        For { note: Some(note), ..self }
    }

    /// The agent it is for.
    pub fn owner(&self) -> &'a Owner {
        self.owner
    }

    /// The justification of a request that does `doing`, written as
    /// `delete the agent 3`.
    pub fn says(&self, doing: &str) -> String {
        let mut says = format!("To {doing}, for the agent {}.", self.owner);
        if let Some(note) = self.note {
            says.push(' ');
            says.push_str(note);
        }
        if let Some(reason) = self.reason {
            says.push_str(" The agent's reason: ");
            says.push_str(reason);
        }
        says
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_justification_says_what_for_whom_and_the_agents_reason() {
        let owner = Owner { template: "9f2c".to_string(), index: 3 };
        assert_eq!(For::agent(&owner).says("list its tools"), "To list its tools, for the agent 9f2c/3.");
        let why = For::asked(&owner, " to test the build ").expect("a reason");
        assert_eq!(why.noting("It was built.").says("make a template"), "To make a template, for the agent 9f2c/3. It was built. The agent's reason: to test the build");
        assert!(For::asked(&owner, "  ").is_err());
    }
}
