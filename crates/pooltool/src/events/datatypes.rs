//! Port of pooltool/events/datatypes.py
//!
//! Work package C12 (see `port/packages.md`).
//!
//! Events, their types and their agents. Python's `Object` union becomes the
//! [`Object`] enum; the borrowed form [`ObjectRef`] lets the factories build an
//! [`Agent`] from a ball, a cue or a cushion without cloning it when no initial
//! state is requested (Python's `Agent.from_object(obj)` reads only `obj.id`
//! and `type(obj)` in that case).
//!
//! File layout (CONTRACT 6.3): `Event` is `{"event_type", "agents", "time"}`,
//! `Agent` is `{"id", "agent_type", "initial", "final"}`. The cattrs hook of
//! upstream (`_disambiguate_agent_structuring`) is registered for JSON and
//! msgpack; the port applies it to every format.

use crate::error::{Error, Result};
use crate::objects::ball::datatypes::Ball;
use crate::objects::cue::datatypes::Cue;
use crate::objects::datatypes::NullObject;
use crate::objects::table::components::{CircularCushionSegment, LinearCushionSegment, Pocket};
use crate::serialize::{Fields, MapBuilder, SerializeFormat, Structure, Value};

crate::str_enum! {
    /// An Enum of event types
    ///
    /// Attributes:
    /// - `NONE`: The null event.
    /// - `BALL_BALL`: A ball-ball collision.
    /// - `BALL_LINEAR_CUSHION`: A ball collision with a linear cushion segment.
    /// - `BALL_CIRCULAR_CUSHION`: A ball collision with a circular cushion segment.
    /// - `BALL_POCKET`: A ball pocket "collision". This marks the point at which
    ///   the ball crosses the *point of no return*.
    /// - `STICK_BALL`: A cue-stick ball collision.
    /// - `BALL_TABLE`: A ball collision into the table surface.
    /// - `BALL_OFF_TABLE`: A ball "collision" with the off-table boundary. This
    ///   marks the moment an airborne ball leaves the table: it crosses one of
    ///   the vertical planes through the cushion nose axes, unless its flight
    ///   carries it into a pocket, in which case it is the moment it flies out
    ///   the far side of the pocket.
    /// - `SPINNING_STATIONARY`: A ball transition from spinning to stationary.
    /// - `ROLLING_STATIONARY`: A ball transition from rolling to stationary.
    /// - `ROLLING_SPINNING`: A ball transition from rolling to spinning.
    /// - `SLIDING_ROLLING`: A ball transition from sliding to rolling.
    pub enum EventType {
        NONE = "none",
        BALL_BALL = "ball_ball",
        BALL_LINEAR_CUSHION = "ball_linear_cushion",
        BALL_CIRCULAR_CUSHION = "ball_circular_cushion",
        BALL_POCKET = "ball_pocket",
        STICK_BALL = "stick_ball",
        BALL_TABLE = "ball_table",
        BALL_OFF_TABLE = "ball_off_table",
        SPINNING_STATIONARY = "spinning_stationary",
        ROLLING_STATIONARY = "rolling_stationary",
        ROLLING_SPINNING = "rolling_spinning",
        SLIDING_ROLLING = "sliding_rolling",
    }
}
crate::str_enum_structure!(EventType);

impl EventType {
    /// Returns whether the member is a collision
    pub fn is_collision(self) -> bool {
        matches!(
            self,
            EventType::BALL_BALL
                | EventType::BALL_CIRCULAR_CUSHION
                | EventType::BALL_LINEAR_CUSHION
                | EventType::BALL_POCKET
                | EventType::STICK_BALL
                | EventType::BALL_TABLE
                | EventType::BALL_OFF_TABLE
        )
    }

    /// Returns whether the member is a transition
    pub fn is_transition(self) -> bool {
        matches!(
            self,
            EventType::SPINNING_STATIONARY
                | EventType::ROLLING_STATIONARY
                | EventType::ROLLING_SPINNING
                | EventType::SLIDING_ROLLING
        )
    }

    /// Returns True if this event type can involve a Ball.
    pub fn has_ball(self) -> bool {
        matches!(
            self,
            EventType::BALL_BALL
                | EventType::BALL_LINEAR_CUSHION
                | EventType::BALL_CIRCULAR_CUSHION
                | EventType::BALL_POCKET
                | EventType::STICK_BALL
                | EventType::BALL_TABLE
                | EventType::BALL_OFF_TABLE
        ) || self.is_transition()
    }

    /// Returns True if this event type can involve a cushion (linear or circular).
    pub fn has_cushion(self) -> bool {
        matches!(
            self,
            EventType::BALL_LINEAR_CUSHION | EventType::BALL_CIRCULAR_CUSHION
        )
    }

    /// Returns True if this event type can involve a Pocket.
    pub fn has_pocket(self) -> bool {
        self == EventType::BALL_POCKET
    }

    /// Returns True if this event type can involve a CueStick.
    pub fn has_stick(self) -> bool {
        self == EventType::STICK_BALL
    }
}

/// `Object = NullObject | Cue | Ball | Pocket | LinearCushionSegment |
/// CircularCushionSegment`.
///
/// The variants are not boxed (port/types.md C.7); most agents are balls.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Object {
    /// A [`NullObject`].
    Null(NullObject),
    /// A [`Cue`].
    Cue(Cue),
    /// A [`Ball`].
    Ball(Ball),
    /// A [`Pocket`].
    Pocket(Pocket),
    /// A [`LinearCushionSegment`].
    LinearCushionSegment(LinearCushionSegment),
    /// A [`CircularCushionSegment`].
    CircularCushionSegment(CircularCushionSegment),
}

/// A borrowed [`Object`]: what `Agent.from_object`, `set_initial` and
/// `set_final` take, so that a caller need not clone an object just to name it.
#[derive(Debug, Clone, Copy)]
pub enum ObjectRef<'a> {
    /// A [`NullObject`].
    Null(&'a NullObject),
    /// A [`Cue`].
    Cue(&'a Cue),
    /// A [`Ball`].
    Ball(&'a Ball),
    /// A [`Pocket`].
    Pocket(&'a Pocket),
    /// A [`LinearCushionSegment`].
    LinearCushionSegment(&'a LinearCushionSegment),
    /// A [`CircularCushionSegment`].
    CircularCushionSegment(&'a CircularCushionSegment),
}

impl<'a> From<&'a NullObject> for ObjectRef<'a> {
    fn from(o: &'a NullObject) -> Self {
        ObjectRef::Null(o)
    }
}
impl<'a> From<&'a Cue> for ObjectRef<'a> {
    fn from(o: &'a Cue) -> Self {
        ObjectRef::Cue(o)
    }
}
impl<'a> From<&'a Ball> for ObjectRef<'a> {
    fn from(o: &'a Ball) -> Self {
        ObjectRef::Ball(o)
    }
}
impl<'a> From<&'a Pocket> for ObjectRef<'a> {
    fn from(o: &'a Pocket) -> Self {
        ObjectRef::Pocket(o)
    }
}
impl<'a> From<&'a LinearCushionSegment> for ObjectRef<'a> {
    fn from(o: &'a LinearCushionSegment) -> Self {
        ObjectRef::LinearCushionSegment(o)
    }
}
impl<'a> From<&'a CircularCushionSegment> for ObjectRef<'a> {
    fn from(o: &'a CircularCushionSegment) -> Self {
        ObjectRef::CircularCushionSegment(o)
    }
}
impl<'a> From<&'a Object> for ObjectRef<'a> {
    fn from(o: &'a Object) -> Self {
        o.as_ref()
    }
}

impl<'a> ObjectRef<'a> {
    /// The object's `id`.
    pub fn id(&self) -> &'a str {
        match *self {
            ObjectRef::Null(o) => &o.id,
            ObjectRef::Cue(o) => &o.id,
            ObjectRef::Ball(o) => &o.id,
            ObjectRef::Pocket(o) => &o.id,
            ObjectRef::LinearCushionSegment(o) => &o.id,
            ObjectRef::CircularCushionSegment(o) => &o.id,
        }
    }

    /// `_class_to_type[type(obj)]`.
    pub fn agent_type(&self) -> AgentType {
        match self {
            ObjectRef::Null(_) => AgentType::NULL,
            ObjectRef::Cue(_) => AgentType::CUE,
            ObjectRef::Ball(_) => AgentType::BALL,
            ObjectRef::Pocket(_) => AgentType::POCKET,
            ObjectRef::LinearCushionSegment(_) => AgentType::LINEAR_CUSHION_SEGMENT,
            ObjectRef::CircularCushionSegment(_) => AgentType::CIRCULAR_CUSHION_SEGMENT,
        }
    }

    /// `obj.copy()` (a ball keeps its history).
    pub fn copy(&self) -> Object {
        match self {
            ObjectRef::Null(o) => Object::Null(o.copy()),
            ObjectRef::Cue(o) => Object::Cue(o.copy()),
            ObjectRef::Ball(o) => Object::Ball(o.copy(false)),
            ObjectRef::Pocket(o) => Object::Pocket(o.copy()),
            ObjectRef::LinearCushionSegment(o) => Object::LinearCushionSegment(o.copy()),
            ObjectRef::CircularCushionSegment(o) => Object::CircularCushionSegment(o.copy()),
        }
    }
}

impl Object {
    /// The borrowed form.
    pub fn as_ref(&self) -> ObjectRef<'_> {
        match self {
            Object::Null(o) => ObjectRef::Null(o),
            Object::Cue(o) => ObjectRef::Cue(o),
            Object::Ball(o) => ObjectRef::Ball(o),
            Object::Pocket(o) => ObjectRef::Pocket(o),
            Object::LinearCushionSegment(o) => ObjectRef::LinearCushionSegment(o),
            Object::CircularCushionSegment(o) => ObjectRef::CircularCushionSegment(o),
        }
    }

    /// The object's `id`.
    pub fn id(&self) -> &str {
        self.as_ref().id()
    }

    /// `_class_to_type[type(obj)]`.
    pub fn agent_type(&self) -> AgentType {
        self.as_ref().agent_type()
    }

    /// The ball, if this is one.
    pub fn as_ball(&self) -> Option<&Ball> {
        match self {
            Object::Ball(b) => Some(b),
            _ => None,
        }
    }

    /// The pocket, if this is one.
    pub fn as_pocket(&self) -> Option<&Pocket> {
        match self {
            Object::Pocket(p) => Some(p),
            _ => None,
        }
    }

    /// The cue, if this is one.
    pub fn as_cue(&self) -> Option<&Cue> {
        match self {
            Object::Cue(c) => Some(c),
            _ => None,
        }
    }

    /// `converter.unstructure(obj)`: cattrs unstructures a union member by its
    /// runtime class.
    pub fn unstructure(&self, fmt: SerializeFormat) -> Value {
        match self {
            Object::Null(o) => o.unstructure(fmt),
            Object::Cue(o) => o.unstructure(fmt),
            Object::Ball(o) => o.unstructure(fmt),
            Object::Pocket(o) => o.unstructure(fmt),
            Object::LinearCushionSegment(o) => o.unstructure(fmt),
            Object::CircularCushionSegment(o) => o.unstructure(fmt),
        }
    }

    /// `converter.structure(v, _type_to_class[agent_type])`.
    pub fn structure(v: &Value, fmt: SerializeFormat, agent_type: AgentType) -> Result<Object> {
        Ok(match agent_type {
            AgentType::NULL => Object::Null(NullObject::structure(v, fmt)?),
            AgentType::CUE => Object::Cue(Cue::structure(v, fmt)?),
            AgentType::BALL => Object::Ball(Ball::structure(v, fmt)?),
            AgentType::POCKET => Object::Pocket(Pocket::structure(v, fmt)?),
            AgentType::LINEAR_CUSHION_SEGMENT => {
                Object::LinearCushionSegment(LinearCushionSegment::structure(v, fmt)?)
            }
            AgentType::CIRCULAR_CUSHION_SEGMENT => {
                Object::CircularCushionSegment(CircularCushionSegment::structure(v, fmt)?)
            }
        })
    }
}

impl From<NullObject> for Object {
    fn from(o: NullObject) -> Self {
        Object::Null(o)
    }
}
impl From<Cue> for Object {
    fn from(o: Cue) -> Self {
        Object::Cue(o)
    }
}
impl From<Ball> for Object {
    fn from(o: Ball) -> Self {
        Object::Ball(o)
    }
}
impl From<Pocket> for Object {
    fn from(o: Pocket) -> Self {
        Object::Pocket(o)
    }
}
impl From<LinearCushionSegment> for Object {
    fn from(o: LinearCushionSegment) -> Self {
        Object::LinearCushionSegment(o)
    }
}
impl From<CircularCushionSegment> for Object {
    fn from(o: CircularCushionSegment) -> Self {
        Object::CircularCushionSegment(o)
    }
}

crate::str_enum! {
    /// An Enum of event agents
    ///
    /// Attributes:
    /// - `NULL`: A null agent.
    /// - `CUE`: A cue stick agent.
    /// - `BALL`: A ball agent.
    /// - `POCKET`: A pocket agent.
    /// - `LINEAR_CUSHION_SEGMENT`: A linear cushion segment agent.
    /// - `CIRCULAR_CUSHION_SEGMENT`: A circular cushion segment agent.
    pub enum AgentType {
        NULL = "null",
        CUE = "cue",
        BALL = "ball",
        POCKET = "pocket",
        LINEAR_CUSHION_SEGMENT = "linear_cushion_segment",
        CIRCULAR_CUSHION_SEGMENT = "circular_cushion_segment",
    }
}
crate::str_enum_structure!(AgentType);

/// An event agent.
///
/// This class represents an agent involved in events. The agent can be in
/// different states before and after an event, represented by `initial` and
/// `final_`.
///
/// Attributes:
/// - `id`: ID for the agent.
/// - `agent_type`: The type of the agent.
/// - `initial`: The state of the agent before an event.
/// - `final_`: The state of the agent after an event (file key `"final"`).
#[derive(Debug, Clone, PartialEq)]
pub struct Agent {
    /// ID for the agent.
    pub id: String,
    /// The type of the agent.
    pub agent_type: AgentType,
    /// The state of the agent before an event.
    pub initial: Option<Object>,
    /// The state of the agent after an event.
    pub final_: Option<Object>,
}

impl Agent {
    /// `Agent(id=id, agent_type=agent_type)`: no initial and no final state.
    pub fn new(id: impl Into<String>, agent_type: AgentType) -> Agent {
        Agent {
            id: id.into(),
            agent_type,
            initial: None,
            final_: None,
        }
    }

    /// The copy that `set_initial` and `set_final` store; a ball drops its
    /// history first (`obj.copy(drop_history=True)`) because histories are
    /// potentially huge. A null agent stores nothing.
    ///
    /// Errors: `AssertionError` if the agent is a ball agent and `obj` is not a
    /// ball (`assert isinstance(obj, Ball)`).
    fn copy_state(&self, obj: ObjectRef<'_>) -> Result<Option<Object>> {
        match self.agent_type {
            AgentType::NULL => Ok(None),
            AgentType::BALL => match obj {
                ObjectRef::Ball(ball) => Ok(Some(Object::Ball(ball.copy(true)))),
                _ => Err(Error::Assertion(String::new())),
            },
            _ => Ok(Some(obj.copy())),
        }
    }

    /// Sets the initial state of the agent (before event resolution).
    ///
    /// This makes a copy of the passed object and sets it to `initial`. Null
    /// agents ignore the call. In the case of a ball agent, history fields are
    /// dropped before copying.
    ///
    /// Errors: `AssertionError` for a ball agent and a non-ball object.
    pub fn set_initial<'a>(&mut self, obj: impl Into<ObjectRef<'a>>) -> Result<()> {
        if let Some(state) = self.copy_state(obj.into())? {
            self.initial = Some(state);
        }
        Ok(())
    }

    /// Sets the final state of the agent (after event resolution); see
    /// [`Agent::set_initial`].
    pub fn set_final<'a>(&mut self, obj: impl Into<ObjectRef<'a>>) -> Result<()> {
        if let Some(state) = self.copy_state(obj.into())? {
            self.final_ = Some(state);
        }
        Ok(())
    }

    /// Creates an agent instance from an object.
    ///
    /// Optionally sets the initial state of the agent based on the provided
    /// object. The final state is not set.
    pub fn from_object<'a>(obj: impl Into<ObjectRef<'a>>, set_initial: bool) -> Agent {
        let obj = obj.into();
        let mut agent = Agent::new(obj.id(), obj.agent_type());

        if set_initial {
            // The agent type comes from the object, so the ball assertion holds.
            agent
                .set_initial(obj)
                .expect("agent type was derived from the object");
        }

        agent
    }

    /// Create a copy.
    pub fn copy(&self) -> Agent {
        self.clone()
    }

    /// Return either the initial or final state of the given agent.
    ///
    /// Errors: `ValueError` if that state is `None`.
    pub(crate) fn _get_state(&self, initial: bool) -> Result<&Object> {
        let obj = if initial {
            self.initial.as_ref()
        } else {
            self.final_.as_ref()
        };
        match obj {
            Some(obj) => Ok(obj),
            None => {
                let which = if initial { "initial" } else { "final" };
                Err(Error::Value(format!(
                    "Agent '{}' has no {} state in this event.",
                    self.id, which
                )))
            }
        }
    }
}

/// `{"id", "agent_type", "initial", "final"}`.
///
/// Reading is upstream's `_disambiguate_agent_structuring`: the keys `id`,
/// `agent_type` and (unless the agent is a null agent) `initial` must exist;
/// `final` must exist for ball and pocket agents only, and is dropped for every
/// other agent type (quirk Q-O2).
impl Structure for Agent {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        let state = |o: &Option<Object>| match o {
            Some(o) => o.unstructure(fmt),
            None => Value::Null,
        };
        MapBuilder::new(fmt)
            .field("id", &self.id)
            .field("agent_type", &self.agent_type)
            .raw("initial", state(&self.initial))
            .raw("final", state(&self.final_))
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let uo = match v {
            Value::Map(m) => m,
            other => {
                return Err(Error::Type(format!(
                    "'{}' object is not subscriptable",
                    other.type_name()
                )));
            }
        };
        let get = |key: &str| -> Result<&Value> {
            uo.get(key).ok_or_else(|| Error::Key(format!("'{key}'")))
        };

        let id = String::structure(get("id")?, fmt)?;
        let agent_type = AgentType::structure(get("agent_type")?, fmt)?;

        // NULL agents always have None initial. Other agents may have None
        // initial if they are unresolved (e.g., events in caches before
        // resolution)
        let initial = if agent_type == AgentType::NULL || get("initial")?.is_null() {
            None
        } else {
            Some(Object::structure(get("initial")?, fmt, agent_type)?)
        };

        // Only BALL and POCKET have final states
        let final_ = if matches!(agent_type, AgentType::BALL | AgentType::POCKET)
            && !get("final")?.is_null()
        {
            Some(Object::structure(get("final")?, fmt, agent_type)?)
        } else {
            None
        };

        Ok(Agent {
            id,
            agent_type,
            initial,
            final_,
        })
    }
}

/// A cushion segment found by [`Event::get_cushion`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cushion<'a> {
    /// A linear cushion segment.
    Linear(&'a LinearCushionSegment),
    /// A circular cushion segment.
    Circular(&'a CircularCushionSegment),
}

/// Represents an event.
///
/// This class models an event characterized by its type, the agents involved, and
/// the time at which the event occurs.
///
/// Agent states before and after event resolution are stored in the
/// [`Agent::initial`] and [`Agent::final_`] attributes of agents within `agents`.
///
/// Attributes:
/// - `event_type`: The type of the event, indicating the nature of the event.
/// - `agents`: The one or two agents involved. Events that are collisions have
///   two agents, while events that are transitions, or events with event type
///   `NONE`, have one agent. By convention, the order of the agents matches how
///   the `EventType` attributes are named.
/// - `time`: The time at which the event occurs.
#[derive(Debug, Clone)]
pub struct Event {
    /// The type of the event.
    pub event_type: EventType,
    /// The agents involved in the event.
    pub agents: Vec<Agent>,
    /// The time at which the event occurs.
    pub time: f64,
    /// Upstream quirk (Q-E1): `simulate` creates its first event with
    /// `null_event(time=0)`, an `int`, and Python writes an `int` as `0`, not
    /// `0.0`. `true` makes [`Event::unstructure`] write `time` as an integer
    /// (`time` must then be integral). Reading never sets it (cattrs turns the
    /// file's `0` into `0.0`), and it does not take part in `==` (`0 == 0.0`).
    pub time_is_int: bool,
}

impl PartialEq for Event {
    /// attrs `==`: event type, agents and time (`0 == 0.0`).
    fn eq(&self, other: &Self) -> bool {
        self.event_type == other.event_type
            && self.agents == other.agents
            && self.time == other.time
    }
}

impl Event {
    /// `Event(event_type=..., agents=..., time=...)`.
    pub fn new(event_type: EventType, agents: Vec<Agent>, time: f64) -> Event {
        Event {
            event_type,
            agents,
            time,
            time_is_int: false,
        }
    }

    /// The same event with a Python `int` as time (quirk Q-E1, see
    /// [`Event::time_is_int`]); `time` must be integral.
    pub fn with_int_time(mut self) -> Event {
        debug_assert!(self.time.fract() == 0.0 && self.time.is_finite());
        self.time_is_int = true;
        self
    }

    /// `repr(event)`. Python prints the object's address; here it is the
    /// address of `self`.
    pub fn repr(&self) -> String {
        let ids: Vec<String> = self.agents.iter().map(|a| format!("'{}'", a.id)).collect();
        let ids = if ids.len() == 1 {
            format!("({},)", ids[0])
        } else {
            format!("({})", ids.join(", "))
        };
        let lines = [
            format!("<Event object at {:#x}>", self as *const Event as usize),
            format!(" ├── type   : {}", self.event_type),
            format!(
                " ├── time   : {}",
                crate::compat::python::float_repr(self.time)
            ),
            format!(" └── agents : {ids}"),
        ];
        lines.join("\n") + "\n"
    }

    /// Retrieves the IDs of the agents involved in the event.
    pub fn ids(&self) -> Vec<String> {
        self.agents.iter().map(|agent| agent.id.clone()).collect()
    }

    /// Create a copy.
    pub fn copy(&self) -> Event {
        self.clone()
    }

    /// Return the Agent with the specified agent_type and ID.
    ///
    /// Errors: `ValueError` if not found.
    pub(crate) fn _find_agent(&self, agent_type: AgentType, agent_id: &str) -> Result<&Agent> {
        for agent in &self.agents {
            if agent.agent_type == agent_type && agent.id == agent_id {
                return Ok(agent);
            }
        }
        Err(Error::Value(format!(
            "No agent of type {agent_type} with ID '{agent_id}' found in this event."
        )))
    }

    /// Return the Ball object with the given ID, either final or initial.
    ///
    /// Errors: `ValueError` if the event does not involve a ball, if no
    /// matching ball is found or if the agent has no such state. `TypeError`
    /// if the stored object is not a ball (Python's `cast` would return it).
    pub fn get_ball(&self, ball_id: &str, initial: bool) -> Result<&Ball> {
        if !self.event_type.has_ball() {
            return Err(Error::Value(format!(
                "Event of type {} does not involve a Ball.",
                self.event_type
            )));
        }

        let agent = self._find_agent(AgentType::BALL, ball_id)?;
        let obj = agent._get_state(initial)?;
        obj.as_ball()
            .ok_or_else(|| Error::Type("the stored object of a ball agent is not a Ball".into()))
    }

    /// Return the Pocket object with the given ID, either final or initial.
    pub fn get_pocket(&self, pocket_id: &str, initial: bool) -> Result<&Pocket> {
        if !self.event_type.has_pocket() {
            return Err(Error::Value(format!(
                "Event of type {} does not involve a Pocket.",
                self.event_type
            )));
        }

        let agent = self._find_agent(AgentType::POCKET, pocket_id)?;
        let obj = agent._get_state(initial)?;
        obj.as_pocket().ok_or_else(|| {
            Error::Type("the stored object of a pocket agent is not a Pocket".into())
        })
    }

    /// Return the cushion segment with the given ID.
    ///
    /// The result is the `initial` state of the agent, which is `None` for an
    /// unresolved event (Python returns `None` then, and so does this port).
    ///
    /// Errors: `ValueError` if the event does not involve a cushion or no
    /// cushion agent has this ID.
    pub fn get_cushion(&self, cushion_id: &str) -> Result<Option<Cushion<'_>>> {
        if !self.event_type.has_cushion() {
            return Err(Error::Value(format!(
                "Event of type {} does not involve a cushion.",
                self.event_type
            )));
        }

        if let Ok(agent) = self._find_agent(AgentType::LINEAR_CUSHION_SEGMENT, cushion_id) {
            return match &agent.initial {
                None => Ok(None),
                Some(Object::LinearCushionSegment(c)) => Ok(Some(Cushion::Linear(c))),
                Some(_) => Err(Error::Type(
                    "the stored object of a linear cushion agent is not a LinearCushionSegment"
                        .into(),
                )),
            };
        }

        if let Ok(agent) = self._find_agent(AgentType::CIRCULAR_CUSHION_SEGMENT, cushion_id) {
            return match &agent.initial {
                None => Ok(None),
                Some(Object::CircularCushionSegment(c)) => Ok(Some(Cushion::Circular(c))),
                Some(_) => Err(Error::Type(
                    "the stored object of a circular cushion agent is not a \
                     CircularCushionSegment"
                        .into(),
                )),
            };
        }

        Err(Error::Value(format!(
            "No agent of linear/circular cushion with ID '{cushion_id}' found in this event."
        )))
    }

    /// Return the cue stick with the given ID.
    ///
    /// Upstream bug (quirk Q-O1), ported: the method checks `has_pocket()` and
    /// looks for a *pocket* agent, so it raises `ValueError` for every
    /// stick-ball event and returns the initial pocket of a ball-pocket event.
    /// The initial state is `None` for an unresolved event.
    pub fn get_stick(&self, stick_id: &str) -> Result<Option<&Pocket>> {
        if !self.event_type.has_pocket() {
            return Err(Error::Value(format!(
                "Event of type {} does not involve a Pocket.",
                self.event_type
            )));
        }

        let agent = self._find_agent(AgentType::POCKET, stick_id)?;
        match &agent.initial {
            None => Ok(None),
            Some(Object::Pocket(p)) => Ok(Some(p)),
            Some(_) => Err(Error::Type(
                "the stored object of a pocket agent is not a Pocket".into(),
            )),
        }
    }
}

/// `{"event_type", "agents", "time"}`.
impl Structure for Event {
    fn unstructure(&self, fmt: SerializeFormat) -> Value {
        MapBuilder::new(fmt)
            .field("event_type", &self.event_type)
            .field("agents", &self.agents)
            .raw(
                "time",
                if self.time_is_int {
                    Value::Int(self.time as i64)
                } else {
                    Value::Float(self.time)
                },
            )
            .build()
    }

    fn structure(v: &Value, fmt: SerializeFormat) -> Result<Self> {
        let f = Fields::new("Event", v, fmt)?;
        Ok(Event {
            event_type: f.req("event_type")?,
            agents: f.req("agents")?,
            time: f.req("time")?,
            time_is_int: false,
        })
    }
}
