use radverk::{
    db::{self, Object},
    storage::{Profile, Result},
};
use std::sync::{
    Arc,
    mpsc::{self, Receiver, TryRecvError},
};

pub type Job<T> = Receiver<Result<T>>;
pub fn start<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Job<T> {
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx
}
pub fn poll<T>(job: &mut Option<Job<T>>) -> Option<Result<T>> {
    let result = match job.as_ref()?.try_recv() {
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => Err("Worker stopped."),
        Ok(result) => result,
    };
    *job = None;
    Some(result)
}

pub type Catalog = Arc<db::schema::Catalog>;
pub struct Source {
    pub retired: bool,
    pub profile: Profile,
    pub login: db::Login,
    pub catalog: Catalog,
    pub nodes: Vec<Node>,
    pub schema: Option<usize>,
    pub status: &'static str,
    pub job: Option<Job<db::schema::Catalog>>,
}
impl Source {
    pub fn new(profile: Profile) -> Self {
        Self {
            retired: false,
            profile,
            login: db::login,
            catalog: Arc::default(),
            nodes: Vec::new(),
            schema: None,
            status: "Press Enter to connect",
            job: None,
        }
    }
    pub fn refresh(&mut self) {
        if self.retired || self.job.is_some() {
            return;
        }
        self.status = "Connecting…";
        self.install(Default::default());
        let p = self.profile.clone();
        let login = self.login;
        self.job = Some(start(move || db::read_using(&p, login, db::schema::load)));
    }
    pub fn tick(&mut self) -> bool {
        let Some(result) = poll(&mut self.job) else {
            return false;
        };
        match result {
            Ok(objects) => {
                self.install(objects);
                self.status = if self.catalog.objects.is_empty() {
                    "No visible objects"
                } else {
                    "Schema loaded"
                };
            }
            Err(msg) => {
                self.install(Default::default());
                self.status = msg;
            }
        }
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Node {
    Schema(usize),
    Object(usize),
}

impl Source {
    pub fn install(&mut self, catalog: db::schema::Catalog) {
        self.catalog = Arc::new(catalog);
        self.schema = self
            .catalog
            .objects
            .iter()
            .position(|o| o.schema == "dbo")
            .or_else(|| (!self.catalog.objects.is_empty()).then_some(0));
        self.rebuild();
    }

    fn rebuild(&mut self) {
        self.nodes.clear();
        let mut first = 0;
        for (i, object) in self.catalog.objects.iter().enumerate() {
            if i == 0 || self.catalog.objects[first].schema != object.schema {
                first = i;
                self.nodes.push(Node::Schema(first));
            }
            if self.schema == Some(first) {
                self.nodes.push(Node::Object(i));
            }
        }
    }

    pub fn toggle(&mut self, first: usize) {
        self.schema = (self.schema != Some(first)).then_some(first);
        self.rebuild();
    }

    pub fn object(&self, row: usize) -> Option<&Object> {
        match *self.nodes.get(row)? {
            Node::Object(i) => self.catalog.objects.get(i),
            Node::Schema(_) => None,
        }
    }

    pub fn locate(&mut self, term: &str) -> Option<(usize, Option<usize>)> {
        let objects = &self.catalog.objects;
        let exact = |name: &str| name.to_lowercase() == term;
        let mut member = None;
        let index = if let Some(i) = objects
            .iter()
            .position(|o| exact(&o.name) || exact(&o.label()))
            .or_else(|| {
                objects
                    .iter()
                    .position(|o| o.label().to_lowercase().contains(term))
            }) {
            i
        } else {
            let (i, j) = objects.iter().enumerate().find_map(|(i, o)| {
                o.columns
                    .iter()
                    .position(|(name, _)| name.to_lowercase().contains(term))
                    .map(|j| (i, j))
            })?;
            member = Some(j);
            i
        };
        Some((self.reveal(index)?, member))
    }

    pub fn reveal(&mut self, index: usize) -> Option<usize> {
        let objects = &self.catalog.objects;
        let schema = &objects.get(index)?.schema;
        self.schema = objects.iter().position(|o| &o.schema == schema);
        self.rebuild();
        self.nodes
            .iter()
            .position(|node| *node == Node::Object(index))
    }
}

pub struct Databases {
    pub entries: Vec<db::Database>,
    pub status: &'static str,
    pub job: Option<Job<Vec<db::Database>>>,
}

impl Databases {
    pub fn load(source: &Source) -> Self {
        // The selected database may have been renamed or dropped.
        let mut p = source.profile.clone();
        p.database = "master".into();
        let login = source.login;
        Self {
            entries: Vec::new(),
            status: "Loading databases…",
            job: Some(start(move || db::read_using(&p, login, db::databases))),
        }
    }
    pub fn tick(&mut self) {
        if let Some(result) = poll(&mut self.job) {
            match result {
                Ok(entries) => {
                    self.entries = entries;
                    self.status = "No visible databases";
                }
                Err(reason) => self.status = reason,
            }
        }
    }
}
