use std::any::Any;
use std::collections::HashMap;
use std::fmt;

pub trait Model: Sized + 'static {
    type Object: 'static;
    type Value: 'static;
    type Kind: Copy + Sync + 'static;
    type Error: 'static;
    type Meta: Sync + 'static;
}

pub type Getter<M> = fn(&<M as Model>::Object) -> <M as Model>::Value;
pub type Setter<M> = fn(&<M as Model>::Object, <M as Model>::Value) -> Result<(), <M as Model>::Error>;

pub trait ClassState: Any + Send + Sync {
    fn clone_state(&self) -> Box<dyn ClassState>;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<T: Any + Send + Sync + Clone> ClassState for T {
    fn clone_state(&self) -> Box<dyn ClassState> {
        Box::new(self.clone())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

pub fn no_state() -> Box<dyn ClassState> {
    Box::new(())
}

pub struct Property<M: Model> {
    pub name: &'static str,
    pub kind: M::Kind,
    pub category: &'static str,
    pub read_only: bool,
    pub serialized: bool,
    pub get: Getter<M>,
    pub set: Option<Setter<M>>,
}

impl<M: Model> Property<M> {
    pub fn is_writable(&self) -> bool {
        !self.read_only && self.set.is_some()
    }
}

pub struct Class<M: Model> {
    pub name: &'static str,
    pub superclass: Option<&'static Class<M>>,
    pub is_abstract: bool,
    pub meta: M::Meta,
    pub properties: &'static [Property<M>],
    pub new_state: fn() -> Box<dyn ClassState>,
}

pub struct Ancestry<M: Model> {
    next: Option<&'static Class<M>>,
}

impl<M: Model> Iterator for Ancestry<M> {
    type Item = &'static Class<M>;

    fn next(&mut self) -> Option<Self::Item> {
        let current = self.next?;
        self.next = current.superclass;
        Some(current)
    }
}

impl<M: Model> Class<M> {
    pub fn ancestry(&'static self) -> Ancestry<M> {
        Ancestry { next: Some(self) }
    }

    pub fn superclasses(&'static self) -> Ancestry<M> {
        Ancestry { next: self.superclass }
    }

    pub fn root(&'static self) -> &'static Class<M> {
        self.ancestry().last().unwrap_or(self)
    }

    pub fn depth(&'static self) -> usize {
        self.superclasses().count()
    }

    pub fn is_a(&'static self, class_name: &str) -> bool {
        self.ancestry().any(|class| class.name == class_name)
    }

    pub fn inherits(&'static self, other: &'static Class<M>) -> bool {
        self.ancestry().any(|class| std::ptr::eq(class, other))
    }

    pub fn is_instantiable(&self) -> bool {
        !self.is_abstract
    }

    pub fn create_state(&self) -> Box<dyn ClassState> {
        (self.new_state)()
    }

    pub fn find_in_chain<T>(&'static self, mut find: impl FnMut(&'static Class<M>) -> Option<T>) -> Option<T> {
        self.ancestry().find_map(&mut find)
    }

    pub fn find_property(&'static self, name: &str) -> Option<&'static Property<M>> {
        self.find_in_chain(|class| class.properties.iter().find(|property| property.name == name))
    }

    pub fn declares_property(&self, name: &str) -> bool {
        self.properties.iter().any(|property| property.name == name)
    }

    pub fn all_properties(&'static self) -> Vec<&'static Property<M>> {
        let mut chain: Vec<&'static Class<M>> = self.ancestry().collect();
        chain.reverse();
        let mut resolved: Vec<&'static Property<M>> = Vec::new();
        for class in chain {
            for property in class.properties {
                match resolved.iter().position(|existing| existing.name == property.name) {
                    Some(index) => resolved[index] = property,
                    None => resolved.push(property),
                }
            }
        }
        resolved
    }
}

impl<M: Model> fmt::Debug for Class<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryError {
    DuplicateClass(&'static str),
    MissingSuperclass { class: &'static str, superclass: &'static str },
    CyclicInheritance(&'static str),
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateClass(name) => write!(f, "class {name} is registered twice"),
            Self::MissingSuperclass { class, superclass } => {
                write!(f, "class {class} inherits from unregistered class {superclass}")
            }
            Self::CyclicInheritance(name) => write!(f, "class {name} inherits from itself"),
        }
    }
}

impl std::error::Error for RegistryError {}

pub struct Registry<M: Model> {
    ordered: Vec<&'static Class<M>>,
    by_name: HashMap<&'static str, &'static Class<M>>,
}

impl<M: Model> Registry<M> {
    pub fn new(classes: &[&'static Class<M>]) -> Result<Self, RegistryError> {
        let mut by_name = HashMap::new();
        for class in classes {
            if by_name.insert(class.name, *class).is_some() {
                return Err(RegistryError::DuplicateClass(class.name));
            }
        }
        for class in classes {
            let mut visited: Vec<*const Class<M>> = Vec::new();
            let mut current = Some(*class);
            while let Some(ancestor) = current {
                let pointer = ancestor as *const Class<M>;
                if visited.contains(&pointer) {
                    return Err(RegistryError::CyclicInheritance(class.name));
                }
                visited.push(pointer);
                current = ancestor.superclass;
            }
            if let Some(superclass) = class.superclass {
                let registered = by_name.get(superclass.name).is_some_and(|found| std::ptr::eq(*found, superclass));
                if !registered {
                    return Err(RegistryError::MissingSuperclass { class: class.name, superclass: superclass.name });
                }
            }
        }
        Ok(Self { ordered: classes.to_vec(), by_name })
    }

    pub fn get(&self, name: &str) -> Option<&'static Class<M>> {
        self.by_name.get(name).copied()
    }

    pub fn all(&self) -> &[&'static Class<M>] {
        &self.ordered
    }

    pub fn subclasses_of(&self, class: &'static Class<M>) -> impl Iterator<Item = &'static Class<M>> + '_ {
        self.ordered
            .iter()
            .copied()
            .filter(move |candidate| !std::ptr::eq(*candidate, class) && candidate.inherits(class))
    }

    pub fn method_table<F: Clone>(
        &self,
        mut declared_methods: impl FnMut(&'static Class<M>) -> Vec<(&'static str, F)>,
    ) -> MethodTable<F> {
        let declared: HashMap<&'static str, Vec<(&'static str, F)>> =
            self.ordered.iter().map(|class| (class.name, declared_methods(class))).collect();
        let mut by_class = HashMap::new();
        for class in &self.ordered {
            let mut chain: Vec<&'static Class<M>> = class.ancestry().collect();
            chain.reverse();
            let mut resolved = HashMap::new();
            for ancestor in chain {
                for (name, method) in declared.get(ancestor.name).into_iter().flatten() {
                    resolved.insert(*name, method.clone());
                }
            }
            by_class.insert(class.name, resolved);
        }
        MethodTable { by_class }
    }
}

pub struct MethodTable<F> {
    by_class: HashMap<&'static str, HashMap<&'static str, F>>,
}

impl<F> MethodTable<F> {
    pub fn resolve(&self, class_name: &str, method: &str) -> Option<&F> {
        self.by_class.get(class_name)?.get(method)
    }

    pub fn methods_of(&self, class_name: &str) -> impl Iterator<Item = (&'static str, &F)> {
        self.by_class
            .get(class_name)
            .into_iter()
            .flat_map(|methods| methods.iter().map(|(name, method)| (*name, method)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Animal {
        name: String,
    }

    struct Zoo;

    impl Model for Zoo {
        type Object = Animal;
        type Value = String;
        type Kind = ();
        type Error = String;
        type Meta = ();
    }

    static ANIMAL: Class<Zoo> = Class {
        name: "Animal",
        superclass: None,
        is_abstract: true,
        meta: (),
        properties: &[
            Property {
                name: "Name",
                kind: (),
                category: "Data",
                read_only: false,
                serialized: true,
                get: |animal| animal.name.clone(),
                set: None,
            },
            Property {
                name: "Sound",
                kind: (),
                category: "Data",
                read_only: true,
                serialized: false,
                get: |_| "...".into(),
                set: None,
            },
        ],
        new_state: no_state,
    };

    static DOG: Class<Zoo> = Class {
        name: "Dog",
        superclass: Some(&ANIMAL),
        is_abstract: false,
        meta: (),
        properties: &[Property {
            name: "Sound",
            kind: (),
            category: "Data",
            read_only: true,
            serialized: false,
            get: |_| "Woof".into(),
            set: None,
        }],
        new_state: no_state,
    };

    static PUPPY: Class<Zoo> = Class {
        name: "Puppy",
        superclass: Some(&DOG),
        is_abstract: false,
        meta: (),
        properties: &[],
        new_state: no_state,
    };

    #[test]
    fn inheritance_chain() {
        assert!(PUPPY.is_a("Animal"));
        assert!(PUPPY.inherits(&DOG));
        assert!(!DOG.inherits(&PUPPY));
        assert_eq!(PUPPY.depth(), 2);
        assert_eq!(PUPPY.root().name, "Animal");
        assert!(!ANIMAL.is_instantiable());
    }

    #[test]
    fn properties_are_inherited_and_overridden() {
        let rex = Animal { name: "Rex".into() };
        assert_eq!((PUPPY.find_property("Name").unwrap().get)(&rex), "Rex");
        assert_eq!((PUPPY.find_property("Sound").unwrap().get)(&rex), "Woof");
        let names: Vec<_> = PUPPY.all_properties().iter().map(|property| property.name).collect();
        assert_eq!(names, ["Name", "Sound"]);
    }

    #[test]
    fn registry_validates_and_resolves_methods() {
        assert_eq!(
            Registry::new(&[&DOG]).err(),
            Some(RegistryError::MissingSuperclass { class: "Dog", superclass: "Animal" })
        );
        let registry = Registry::new(&[&ANIMAL, &DOG, &PUPPY]).unwrap();
        assert_eq!(registry.subclasses_of(&ANIMAL).count(), 2);
        let table = registry.method_table(|class| match class.name {
            "Animal" => vec![("Speak", "generic"), ("Eat", "eat")],
            "Dog" => vec![("Speak", "bark")],
            _ => vec![],
        });
        assert_eq!(table.resolve("Puppy", "Speak"), Some(&"bark"));
        assert_eq!(table.resolve("Puppy", "Eat"), Some(&"eat"));
        assert_eq!(table.resolve("Animal", "Speak"), Some(&"generic"));
    }
}
